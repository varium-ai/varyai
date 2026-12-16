#[allow(unused_imports)]
pub use varyai_protocol_bridge::providers::transform_codex_chat::*;

use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::security::history_provenance::{DlpHistoryMapping, DlpHistoryProjection};
use serde_json::Value;

#[allow(dead_code)]
pub fn responses_to_chat_completions(body: Value) -> Result<Value, ProxyError> {
    varyai_protocol_bridge::providers::transform_codex_chat::responses_to_chat_completions(body)
        .map_err(Into::into)
}

#[allow(dead_code)]
pub fn responses_to_chat_completions_with_reasoning(
    body: Value,
    reasoning_config: Option<&CodexChatReasoningConfig>,
) -> Result<Value, ProxyError> {
    varyai_protocol_bridge::providers::transform_codex_chat::responses_to_chat_completions_with_reasoning(
        body,
        reasoning_config,
    )
    .map_err(Into::into)
}

/// Carry only exact source coordinates through the actual conversion operations.
pub fn responses_to_chat_completions_with_reasoning_and_history(
    body: impl std::borrow::Borrow<Value>,
    reasoning_config: Option<&CodexChatReasoningConfig>,
    projection: Option<&DlpHistoryProjection<'_>>,
) -> Result<(Value, Option<DlpHistoryMapping>), ProxyError> {
    varyai_protocol_bridge::providers::transform_codex_chat::responses_to_chat_completions_with_reasoning_and_history_generic(
        body,
        reasoning_config,
        projection,
    )
    .map_err(Into::into)
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod history_source_trace_tests {
    use super::*;
    use crate::proxy::security::{
        history_provenance::{DlpHistoryMapping, DlpHistoryProjection, DlpHistoryTarget},
        ActualAttemptBinding, DlpRequestLease, DlpTokenStore,
    };

    fn history_fixture() -> (DlpTokenStore, DlpRequestLease, ActualAttemptBinding, Value) {
        let Some((store, lease)) =
            DlpTokenStore::history_fixture_lease_for_test("synthetic-converter-history")
        else {
            panic!("synthetic history admission must succeed");
        };
        let Some(binding) = lease.history_binding_for_test(
            "synthetic-provider",
            "chat",
            "https://synthetic.invalid/v1/chat/completions",
            Some("synthetic-principal"),
        ) else {
            panic!("synthetic history binding must succeed");
        };
        let delivered = serde_json::json!({"id": "synthetic-response", "status": "completed", "output": [
            {"id": "synthetic-reasoning", "type": "reasoning", "summary": [
                {"type": "summary_text", "text": "Synthetic first thought."},
                {"type": "summary_text", "text": "Synthetic second thought."}]},
            {"id": "synthetic-message", "type": "message", "role": "assistant", "status": "completed", "content": [
                {"type": "output_text", "text": "Synthetic first commentary.", "annotations": []},
                {"type": "output_text", "text": "Synthetic second commentary.", "annotations": []}]},
            {"id": "synthetic-call-item", "type": "function_call", "call_id": "synthetic-call", "name": "synthetic_tool", "arguments": "{}",
                "reasoning_content": "Synthetic call thought."}
        ]});
        publish_fixture(&lease, &binding, &delivered);
        (store, lease, binding, delivered)
    }

    fn publish_fixture(lease: &DlpRequestLease, binding: &ActualAttemptBinding, delivered: &Value) {
        let Some(pending) = lease.capture_delivered_history(binding, delivered) else {
            panic!("synthetic delivered history capture must succeed");
        };
        assert!(
            lease.publish_delivered_history(binding, pending),
            "synthetic delivered history publication must succeed"
        );
    }

    fn trace_convert(
        body: Value,
        config: Option<&CodexChatReasoningConfig>,
        projection: Option<&DlpHistoryProjection<'_>>,
    ) -> (Value, Option<DlpHistoryMapping>) {
        let Ok(converted) =
            responses_to_chat_completions_with_reasoning_and_history(body, config, projection)
        else {
            panic!("synthetic request conversion must succeed");
        };
        converted
    }

    fn validates(
        mapping: &Option<DlpHistoryMapping>,
        lease: &DlpRequestLease,
        binding: &ActualAttemptBinding,
        body: &Value,
        target: DlpHistoryTarget,
    ) -> bool {
        mapping
            .as_ref()
            .is_some_and(|mapping| mapping.validates_target(lease, binding, body, target))
    }

    #[test]
    fn history_source_trace_follows_pending_commentary_tool_merge_and_system_reindex() {
        let (_store, lease, binding, delivered) = history_fixture();
        let request = serde_json::json!({"instructions": "Synthetic root instruction.", "input": [
            {"type": "message", "role": "developer", "content": "Synthetic first instruction."},
            delivered["output"][0].clone(), delivered["output"][1].clone(), delivered["output"][2].clone(),
            {"type": "function_call_output", "call_id": "synthetic-call", "output": "Synthetic result."},
            {"type": "message", "role": "developer", "content": "Synthetic last instruction."},
            {"type": "message", "role": "user", "content": "Synthetic continuation."}
        ]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
        assert!(
            converted["messages"][1]["content"]
                == "Synthetic first commentary.\nSynthetic second commentary.",
            "source tracing must preserve commentary joining"
        );
        assert!(
            converted["messages"][1]["reasoning_content"] == "Synthetic first thought.\n\nSynthetic second thought.\n\nSynthetic call thought.",
            "source tracing must preserve pending reasoning and call merging"
        );
        for target in [
            DlpHistoryTarget::ChatContent { message_index: 1 },
            DlpHistoryTarget::ChatReasoning { message_index: 1 },
        ] {
            assert!(
                validates(&mapping, &lease, &binding, &converted, target),
                "complete trusted source coordinates must survive conversion and reindexing"
            );
        }
        for target in [
            DlpHistoryTarget::ChatContent { message_index: 0 },
            DlpHistoryTarget::ChatContent { message_index: 2 },
            DlpHistoryTarget::ChatContent { message_index: 3 },
        ] {
            assert!(
                !validates(&mapping, &lease, &binding, &converted, target),
                "system instructions and tool or user text must remain unmapped"
            );
        }
        let Ok(strict) = responses_to_chat_completions_with_reasoning(request, None) else {
            panic!("synthetic strict conversion must succeed");
        };
        assert!(
            converted == strict,
            "tracing must not change request semantics"
        );
    }

    #[test]
    fn history_source_trace_attaches_trailing_reasoning_without_crossing_user_boundary() {
        let (_store, lease, binding, delivered) = history_fixture();
        let request = serde_json::json!({"input": [
            delivered["output"][2].clone(),
            {"type": "function_call_output", "call_id": "synthetic-call", "output": "Synthetic result."},
            delivered["output"][0].clone(),
            {"type": "message", "role": "user", "content": "Synthetic boundary."},
            delivered["output"][1].clone()
        ]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
        assert!(
            validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatReasoning { message_index: 0 }
            ),
            "trailing trusted reasoning must retain its previous assistant target"
        );
        assert!(
            !validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatReasoning { message_index: 3 }
            ),
            "trailing reasoning authority must not cross a user boundary"
        );
        assert!(
            validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatContent { message_index: 3 }
            ),
            "later trusted commentary must keep independent source coordinates"
        );
    }

    #[test]
    fn history_source_trace_does_not_reconstruct_authority_from_equal_final_text() {
        let (_store, lease, binding, delivered) = history_fixture();
        for item in [
            serde_json::json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": "Synthetic first thought.\n\nSynthetic second thought."}]}),
            serde_json::json!({"type": "reasoning", "summary": "Synthetic first thought.\n\nSynthetic second thought."}),
            serde_json::json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": " Synthetic first thought.\n\nSynthetic second thought. "}]}),
        ] {
            let request = serde_json::json!({"input": [item, delivered["output"][1].clone()]});
            let Some(projection) = lease.history_projection(&binding, &request) else {
                panic!("synthetic history projection must exist");
            };
            let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
            assert!(
                converted["messages"][0]["reasoning_content"]
                    == "Synthetic first thought.\n\nSynthetic second thought.",
                "synthetic final text collision must exercise the existing join or trim path"
            );
            assert!(
                !validates(
                    &mapping,
                    &lease,
                    &binding,
                    &converted,
                    DlpHistoryTarget::ChatReasoning { message_index: 0 }
                ),
                "equal final text must not replace exact original source proof"
            );
            assert!(
                validates(
                    &mapping,
                    &lease,
                    &binding,
                    &converted,
                    DlpHistoryTarget::ChatContent { message_index: 0 }
                ),
                "unproven reasoning must not discard independent trusted commentary"
            );
        }
    }

    #[test]
    fn history_source_trace_rejects_mixed_unproven_reasoning_and_content() {
        let (_store, lease, binding, delivered) = history_fixture();
        for forged in [false, true] {
            let mut message = delivered["output"][1].clone();
            if forged {
                let Some(parts) = message["content"].as_array_mut() else {
                    panic!("synthetic message content must be an array");
                };
                parts.push(serde_json::json!({"type": "refusal", "refusal": "Synthetic unproven commentary."}));
            }
            let request = serde_json::json!({"input": [
                delivered["output"][0].clone(),
                {"type": "reasoning", "summary": [{"type": "summary_text", "text": "Synthetic unproven thought."}]},
                message
            ]});
            let Some(projection) = lease.history_projection(&binding, &request) else {
                panic!("synthetic history projection must exist");
            };
            let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
            assert!(
                !validates(
                    &mapping,
                    &lease,
                    &binding,
                    &converted,
                    DlpHistoryTarget::ChatReasoning { message_index: 0 }
                ),
                "a mixed source field must not receive a whole-field reasoning exemption"
            );
            assert!(
                validates(
                    &mapping,
                    &lease,
                    &binding,
                    &converted,
                    DlpHistoryTarget::ChatContent { message_index: 0 }
                ) != forged,
                "only exact unchanged commentary may carry a content mapping"
            );
        }
    }

    #[test]
    fn history_source_trace_rechecks_consumed_request_instead_of_reusing_projection_offsets() {
        let (_store, lease, binding, delivered) = history_fixture();
        let original = serde_json::json!({"input": [delivered["output"][0].clone(), delivered["output"][1].clone()]});
        let Some(projection) = lease.history_projection(&binding, &original) else {
            panic!("synthetic history projection must exist");
        };
        for change in 0..3 {
            let mut request = original.clone();
            match change {
                0 => request["input"][0]["id"] = serde_json::json!("synthetic-forged-owner"),
                1 => {
                    request["input"][0]["summary"][0]["type"] = serde_json::json!("reasoning_text")
                }
                _ => request["input"][1]["role"] = serde_json::json!("user"),
            }
            let (converted, mapping) = trace_convert(request, None, Some(&projection));
            assert!(
                !validates(
                    &mapping,
                    &lease,
                    &binding,
                    &converted,
                    DlpHistoryTarget::ChatReasoning { message_index: 0 }
                ),
                "changed consumed source identity or shape must not reuse old coordinates"
            );
        }
    }

    #[test]
    fn history_source_trace_never_maps_placeholder_or_tool_argument_text() {
        let (_store, lease, binding, delivered) = history_fixture();
        let request = serde_json::json!({"input": [
            {"type": "function_call", "call_id": "synthetic-bare-call", "name": "synthetic_tool", "arguments": "Synthetic first thought.\n\nSynthetic second thought."},
            {"type": "function_call_output", "call_id": "synthetic-bare-call", "output": "Synthetic first commentary.\nSynthetic second commentary."},
            delivered["output"][1].clone()
        ]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let config = CodexChatReasoningConfig {
            requires_tool_reasoning_placeholder: Some(true),
            ..Default::default()
        };
        let (converted, mapping) = trace_convert(request.clone(), Some(&config), Some(&projection));
        assert!(
            converted["messages"][0]["reasoning_content"] == "tool call",
            "synthetic compatibility must exercise placeholder insertion"
        );
        for target in [
            DlpHistoryTarget::ChatReasoning { message_index: 0 },
            DlpHistoryTarget::ChatContent { message_index: 0 },
            DlpHistoryTarget::ChatContent { message_index: 1 },
        ] {
            assert!(
                !validates(&mapping, &lease, &binding, &converted, target),
                "placeholder and tool carriers must never become source proof"
            );
        }
        assert!(
            validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatContent { message_index: 2 }
            ),
            "trusted assistant text must remain separately mapped"
        );
        let (without_projection, no_mapping) = trace_convert(request, Some(&config), None);
        assert!(
            without_projection == converted,
            "missing optional tracing must preserve conversion"
        );
        assert!(
            no_mapping.is_none(),
            "missing projection must remain strict"
        );
    }
    #[test]
    fn history_source_trace_duplicate_pending_text_never_upgrades_unproven_existing_reasoning() {
        let (_store, lease, binding, delivered) = history_fixture();
        for trusted_existing in [false, true] {
            let mut call = delivered["output"][2].clone();
            call["reasoning_content"] =
                serde_json::json!("Synthetic first thought.\n\nSynthetic second thought.");
            let request = if trusted_existing {
                serde_json::json!({"input": [delivered["output"][0].clone(), delivered["output"][1].clone(), call]})
            } else {
                serde_json::json!({"input": [
                    {"type": "message", "role": "assistant", "content": "Synthetic unproven commentary.",
                        "reasoning_content": "Synthetic first thought.\n\nSynthetic second thought."},
                    delivered["output"][0].clone(), call
                ]})
            };
            let Some(projection) = lease.history_projection(&binding, &request) else {
                panic!("synthetic history projection must exist");
            };
            let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
            assert!(
                converted["messages"][0]["reasoning_content"]
                    == "Synthetic first thought.\n\nSynthetic second thought.",
                "duplicate fixture must exercise unchanged existing reasoning"
            );
            assert!(
                validates(&mapping, &lease, &binding, &converted, DlpHistoryTarget::ChatReasoning { message_index: 0 }) == trusted_existing,
                "ignored duplicate text must preserve existing trust without creating new authority"
            );
        }
    }

    #[test]
    fn history_source_trace_trimming_proven_source_still_requires_strict_fallback() {
        let (_store, lease, binding, mut delivered) = history_fixture();
        delivered["output"][0]["summary"][0]["text"] =
            serde_json::json!(" Synthetic first thought.");
        publish_fixture(&lease, &binding, &delivered);
        let request = serde_json::json!({"input": [delivered["output"][0].clone(), delivered["output"][1].clone()]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
        assert!(
            converted["messages"][0]["reasoning_content"]
                == "Synthetic first thought.\n\nSynthetic second thought.",
            "synthetic trusted source must exercise actual converter trimming"
        );
        assert!(
            !validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatReasoning { message_index: 0 }
            ),
            "changed trusted source bytes must not gain converted authority"
        );
        assert!(
            validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatContent { message_index: 0 }
            ),
            "strict fallback must stay confined to the changed field"
        );
    }

    #[test]
    fn history_source_trace_partial_segment_dedup_cannot_exempt_unproven_added_text() {
        let (_store, lease, binding, delivered) = history_fixture();
        let mut call = delivered["output"][2].clone();
        call["reasoning_content"] =
            serde_json::json!("Synthetic first thought.\n\nSynthetic injected segment.");
        let request = serde_json::json!({"input": [delivered["output"][0].clone(), delivered["output"][1].clone(), call]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
        assert!(
            converted["messages"][0]["reasoning_content"] == "Synthetic first thought.\n\nSynthetic second thought.\n\nSynthetic injected segment.",
            "synthetic fixture must exercise partial segment deduplication"
        );
        assert!(
            !validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatReasoning { message_index: 0 }
            ),
            "retained unproven segment must invalidate whole-field reasoning authority"
        );
        assert!(
            validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatContent { message_index: 0 }
            ),
            "partial reasoning deduplication must not affect independent content proof"
        );
    }

    #[test]
    fn history_source_trace_media_flush_preserves_later_assistant_coordinates() {
        let (_store, lease, binding, delivered) = history_fixture();
        let request = serde_json::json!({"input": [
            delivered["output"][2].clone(),
            {"type": "function_call_output", "call_id": "synthetic-call", "output": [
                {"type": "input_image", "image_url": "data:image/png;base64,U1lOVEhFVElD"}]},
            delivered["output"][0].clone(), delivered["output"][1].clone()
        ]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
        assert!(
            converted["messages"][2]["role"] == "user",
            "synthetic media fixture must insert a user carrier"
        );
        for target in [
            DlpHistoryTarget::ChatReasoning { message_index: 0 },
            DlpHistoryTarget::ChatContent { message_index: 3 },
            DlpHistoryTarget::ChatReasoning { message_index: 3 },
        ] {
            assert!(
                validates(&mapping, &lease, &binding, &converted, target),
                "media flush must preserve actual assistant source targets"
            );
        }
        assert!(
            !validates(
                &mapping,
                &lease,
                &binding,
                &converted,
                DlpHistoryTarget::ChatContent { message_index: 2 }
            ),
            "synthetic media carrier must not acquire assistant content authority"
        );
    }

    #[test]
    fn history_source_trace_fixture_accounting_is_independent_of_another_live_fixture() {
        let (store, _lease, _binding, _delivered) = history_fixture();
        let Some(baseline) = store.history_metadata_bytes_for_test() else {
            panic!("synthetic_history_baseline_unavailable");
        };
        let (other_store, other_lease, other_binding, other_delivered) = history_fixture();
        assert!(
            store.history_metadata_bytes_for_test() == Some(baseline),
            "history_fixture_shared_ledger"
        );
        drop((other_delivered, other_binding, other_lease, other_store));
        assert!(
            store.history_metadata_bytes_for_test() == Some(baseline),
            "history_fixture_drop_changed_independent_ledger"
        );
    }

    #[test]
    fn history_source_trace_snapshot_preserves_function_and_custom_targets() {
        for custom in [false, true] {
            let (store, lease, binding, _) = history_fixture();
            let call = if custom {
                serde_json::json!({"id":"synthetic-custom-item","type":"custom_tool_call",
                    "call_id":"synthetic-custom","name":"synthetic_tool","input":"synthetic input",
                    "reasoning_content":"Synthetic custom thought."})
            } else {
                serde_json::json!({"id":"synthetic-function-item","type":"function_call",
                    "call_id":"synthetic-function","name":"synthetic_tool","arguments":"{}",
                    "reasoning_content":"Synthetic function thought."})
            };
            let delivered = serde_json::json!({"output":[call]});
            publish_fixture(&lease, &binding, &delivered);
            let request = serde_json::json!({"input":delivered["output"]});
            let Some(projection) = lease.history_projection(&binding, &request) else {
                panic!("synthetic call projection must exist");
            };
            let Some(baseline) = store.history_metadata_bytes_for_test() else {
                panic!("synthetic ledger must be readable");
            };
            let Ok(strict) = responses_to_chat_completions_with_reasoning(request.clone(), None)
            else {
                panic!("synthetic call conversion must succeed");
            };
            let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
            assert!(
                converted == strict,
                "snapshot must not change tool conversion"
            );
            let target = DlpHistoryTarget::ChatReasoning { message_index: 0 };
            assert!(
                validates(&mapping, &lease, &binding, &converted, target),
                "complete function and custom call targets must retain proof"
            );
            let mut changed = converted.clone();
            changed["messages"][0]["tool_calls"][0]["id"] =
                serde_json::json!("synthetic-reassigned-call");
            assert!(
                !validates(&mapping, &lease, &binding, &changed, target),
                "same reasoning must not authorize a different tool target"
            );
            drop(mapping);
            assert!(
                store.history_metadata_bytes_for_test() == Some(baseline),
                "converter target snapshot must release all optional charges"
            );
        }
    }

    #[test]
    fn history_source_trace_optional_metadata_miss_preserves_strict_conversion() {
        use crate::proxy::security::history_allocation_test_support::fail_metadata_after;

        let (store, lease, binding, delivered) = history_fixture();
        let request = serde_json::json!({"input": [
            delivered["output"][0].clone(), delivered["output"][1].clone(),
            delivered["output"][2].clone()
        ]});
        let Some(projection) = lease.history_projection(&binding, &request) else {
            panic!("synthetic history projection must exist");
        };
        let Ok(strict) = responses_to_chat_completions_with_reasoning(request.clone(), None) else {
            panic!("synthetic strict conversion must succeed");
        };
        let Some(charged_before) = store.history_metadata_bytes_for_test() else {
            panic!("synthetic history ledger must be readable");
        };
        // Fail mapping, pending reasoning, content, call reasoning, and the final
        // target snapshot in order, including failure after earlier targets exist.
        for successful_owners in 0..5 {
            let guard = fail_metadata_after(successful_owners);
            let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
            assert!(
                converted == strict,
                "optional metadata failure must preserve the complete strict conversion"
            );
            assert!(
                mapping.is_none(),
                "optional metadata failure must discard earlier targets as well"
            );
            drop(guard);
            let Some(charged_after) = store.history_metadata_bytes_for_test() else {
                panic!("synthetic history ledger must be readable");
            };
            assert!(
                charged_after == charged_before,
                "optional failed trace must release every temporary charge"
            );
        }
        let (converted, mapping) = trace_convert(request.clone(), None, Some(&projection));
        for target in [
            DlpHistoryTarget::ChatContent { message_index: 0 },
            DlpHistoryTarget::ChatReasoning { message_index: 0 },
        ] {
            assert!(
                validates(&mapping, &lease, &binding, &converted, target),
                "scoped metadata failure must not disable later independent conversions"
            );
        }
    }
}

use super::payload_budget::PayloadBudget;
use super::payload_json::{test_support, NamespacePlan, PayloadJson, NODE_BYTES};
use super::tokenization::TokenError;
use crate::proxy::providers::transform_codex_responses_namespace::StackToolName;
use serde_json::Value;

#[cfg(test)]
mod outbound_tail_tests {
    use super::*;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};

    fn equivalent(source: &Value, patch: Option<&Value>) {
        let source_before = serde_json::to_vec(source).expect("synthetic source");
        let patch_before = patch.map(|value| serde_json::to_vec(value).expect("synthetic patch"));
        let expected =
            crate::proxy::forwarder::legacy_outbound_tail_for_test(source.clone(), patch);
        let budget = PayloadBudget::with_limit(8 * 1024 * 1024);
        let output = PayloadJson::try_outbound_tail(source, patch, budget.clone(), budget.limit())
            .expect("synthetic tail");
        assert_eq!(output.as_value(), &expected);
        assert_eq!(
            serde_json::to_vec(output.as_value()).expect("synthetic output"),
            serde_json::to_vec(&expected).expect("synthetic legacy")
        );
        assert_eq!(
            serde_json::to_vec(source).expect("synthetic source"),
            source_before
        );
        assert_eq!(
            patch.map(|value| serde_json::to_vec(value).expect("synthetic patch")),
            patch_before
        );
        drop(output);
        assert_eq!(budget.used(), 0);
    }

    #[test]
    fn guarded_outbound_tail_equal_scalar_keeps_original_signed_zero_bytes() {
        equivalent(
            &json!({"temperature":-0.0}),
            Some(&json!({"temperature":0.0})),
        );
        equivalent(
            &json!({"temperature":0.0}),
            Some(&json!({"temperature":-0.0})),
        );
    }

    #[test]
    fn guarded_outbound_tail_equal_arrays_compare_filtered_source_to_raw_patch() {
        equivalent(
            &json!({"data":[{"z":-0.0,"_private":1}]}),
            Some(&json!({"data":[{"z":0.0}]})),
        );
        equivalent(
            &json!({"data":[{"z":-0.0}]}),
            Some(&json!({"data":[{"z":0.0,"_private":1}]})),
        );
        equivalent(
            &json!({"properties":[[{"_name":{"z":-0.0,"_private":1}}]]}),
            Some(&json!({"properties":[[{"_name":{"z":0.0}}]]})),
        );
        equivalent(
            &json!({"data":[[{"z":-0.0,"nested":{"old":true}}]]}),
            Some(&json!({"data":[[{"z":0.0,"nested":{"new":true}}]]})),
        );
        equivalent(
            &json!({"data":[{"z":-0.0,"nested":{"_private":1,"keep":2}}],"sibling":1}),
            Some(&json!({"data":[{"z":0.0,"nested":{"keep":2}}],"sibling":2})),
        );
        for name in ["properties", "patternProperties", "definitions", "$defs"] {
            equivalent(
                &json!({name:[[{"_name":{"z":-0.0,"_private":1}}]]}),
                Some(&json!({name:[[{"_name":{"z":0.0}}]]})),
            );
            equivalent(
                &json!({name:[[{"_name":{"z":-0.0}}]]}),
                Some(&json!({name:[[{"_name":{"z":0.0,"_private":1}}]]})),
            );
        }
    }

    #[test]
    fn guarded_outbound_tail_matches_actual_legacy_values_and_bytes() {
        let values = [
            Value::Null,
            json!(false),
            json!(7),
            json!("synthetic"),
            json!([{"_private":1,"z":2,"a":3},[null]]),
            json!({"z":0,"a":{"z":1,"a":2,"_private":3},"stream":false,"_private":{"old":1}}),
            json!({"array":[{"stream":false,"_private":1}],"nested":{"stream":false}}),
        ];
        let patches = [
            json!(null),
            json!(false),
            json!([]),
            json!({}),
            json!({"stream":true}),
            json!({"_private":{"new":2}}),
            json!({"z":null,"a":{"new":1,"_private":4},"array":{},"nested":{"stream":true}}),
            json!({"a":[{"_private":1,"z":3,"a":2}],"array":null}),
        ];
        for source in &values {
            equivalent(source, None);
            for patch in &patches {
                equivalent(source, Some(patch));
            }
        }
        let source = json!({"_private":{"inherited":1},"nested":{"_private":{"inherited":2}}});
        let patch = json!({"_private":{"new":3},"nested":{"_private":{"new":4}}});
        equivalent(&source, Some(&patch));
        let budget = PayloadBudget::with_limit(1024 * 1024);
        let output = PayloadJson::try_outbound_tail(
            &json!(null),
            Some(&json!({"stream":true})),
            budget.clone(),
            budget.limit(),
        )
        .expect("root replacement");
        assert_eq!(output.as_value()["stream"], true);
        let output = PayloadJson::try_outbound_tail(
            &json!({"stream":false}),
            Some(&json!({"stream":true})),
            budget.clone(),
            budget.limit(),
        )
        .expect("protected root");
        assert_eq!(output.as_value()["stream"], false);
    }

    #[test]
    fn guarded_outbound_tail_preserves_schema_names_through_nested_arrays() {
        for name in ["properties", "patternProperties", "definitions", "$defs"] {
            let source = json!({name:[[{
                "_named":{"_private":1,"z":2,"properties":{"_inner":{"_private":3,"type":"string"}}},
                "normal":{"_private":4,"type":"object"}
            }]],"outside":[[{"_private":5,"visible":6}]]});
            let patch = json!({name:[[{
                "_patched":{"_private":7,"type":"number"},"b":{"type":"boolean"}
            }]],"outside":{"stream":true,"_private":8}});
            equivalent(&source, None);
            equivalent(&source, Some(&patch));
            equivalent(
                &json!({name:{"_named":{"old":true}}}),
                Some(&json!({name:{"_named":{"new":true,"_private":0}}})),
            );
        }
    }

    fn capacity_fixture() -> (Value, Value) {
        (
            json!({"a":1,"b":2,"c":3,"d":4,"e":5,"nested":{"old":"synthetic"}}),
            json!({"a":6,"b":7,"c":8,"d":9,"e":0,"nested":{"new":"p".repeat(4096)}}),
        )
    }

    #[test]
    fn guarded_outbound_tail_exact_capacity_includes_temporary_key_plans() {
        let (source, patch) = capacity_fixture();
        let budget = PayloadBudget::with_limit(1024 * 1024);
        let source_owner = PayloadJson::try_from_value(&source, budget.clone(), budget.limit())
            .expect("source owner");
        let source_charge = budget.used();
        let output = PayloadJson::try_outbound_tail(
            source_owner.as_value(),
            Some(&patch),
            budget.clone(),
            budget.limit(),
        )
        .expect("tail");
        let output_charge = budget.used() - source_charge;
        let independent =
            PayloadJson::try_from_value(output.as_value(), budget.clone(), budget.limit())
                .expect("independent measure");
        assert_eq!(budget.used(), source_charge + 2 * output_charge);
        drop(independent);
        drop(output);
        assert_eq!(budget.used(), source_charge);
        drop(source_owner);
        assert_eq!(budget.used(), 0);
        // Twelve borrowed source/patch keys: growth 4 -> 8 -> 16. The old
        // eight-slot allocation overlaps the new sixteen-slot allocation.
        let key_peak = (8 + 16) * std::mem::size_of::<&str>();
        for (limit, success) in [
            (output_charge + key_peak, true),
            (output_charge + key_peak - 1, false),
        ] {
            let budget = PayloadBudget::with_limit(limit);
            let result =
                PayloadJson::try_outbound_tail(&source, Some(&patch), budget.clone(), limit);
            assert_eq!(result.is_ok(), success, "exact tail/key-plan peak");
            if let Ok(output) = result {
                assert_eq!(
                    budget.used(),
                    output_charge,
                    "temporary plans must be released"
                );
                drop(output);
            }
            assert_eq!(budget.used(), 0);
        }
    }

    #[test]
    fn guarded_outbound_tail_nested_key_plans_and_local_limit_are_exact() {
        let source = json!({"outer":{"inner":{"leaf":"synthetic"}}});
        let measure = PayloadBudget::with_limit(1024 * 1024);
        let output =
            PayloadJson::try_outbound_tail(&source, None, measure.clone(), measure.limit())
                .expect("nested measure");
        let charge = measure.used();
        drop(output);
        // Three simultaneous four-slot borrowed-key plans, one at each object.
        let peak = 3 * 4 * std::mem::size_of::<&str>();
        for (limit, local_limit, success) in [
            (charge + peak, charge, true),
            (charge + peak - 1, charge, false),
            (charge + peak, charge - 1, false),
        ] {
            let budget = PayloadBudget::with_limit(limit);
            let result = PayloadJson::try_outbound_tail(&source, None, budget.clone(), local_limit);
            assert_eq!(result.is_ok(), success);
            drop(result);
            assert_eq!(budget.used(), 0);
        }
        // No key plan is allocated for primitive roots.
        let primitive = json!("synthetic");
        let charge = NODE_BYTES + "synthetic".len();
        let budget = PayloadBudget::with_limit(charge);
        let output = PayloadJson::try_outbound_tail(&primitive, None, budget.clone(), charge)
            .expect("exact primitive");
        assert_eq!(budget.used(), charge);
        drop(output);
        assert_eq!(budget.used(), 0);
    }

    #[test]
    fn guarded_outbound_tail_refuses_before_output_construction_and_rolls_back() {
        use test_support::{Action, Phase};
        let (source, patch) = capacity_fixture();
        let source_before = source.to_string();
        let patch_before = patch.to_string();
        let measure = PayloadBudget::with_limit(1024 * 1024);
        let output =
            PayloadJson::try_outbound_tail(&source, Some(&patch), measure.clone(), measure.limit())
                .expect("measure");
        let charge = measure.used();
        drop(output);
        let allocations = Rc::new(Cell::new(0));
        for local_refusal in [false, true] {
            let budget = PayloadBudget::with_limit(if local_refusal {
                charge * 2
            } else {
                charge - 1
            });
            let observed = allocations.clone();
            let hook = test_support::install(move |event| {
                if event.phase == Phase::BeforeAllocation {
                    observed.set(observed.get() + 1);
                }
                Action::Continue
            });
            let local_limit = if local_refusal {
                charge - 1
            } else {
                charge * 2
            };
            let result =
                PayloadJson::try_outbound_tail(&source, Some(&patch), budget.clone(), local_limit);
            assert!(matches!(result, Err(TokenError::CapacityExceeded)));
            assert_eq!(allocations.get(), 0);
            assert_eq!(budget.used(), 0);
            drop(hook);
        }
        // Fail every individual output allocation, including after partial trees.
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let hook = test_support::install(move |event| {
            if event.phase == Phase::BeforeAllocation {
                observed.set(observed.get() + 1);
            }
            Action::Continue
        });
        let output =
            PayloadJson::try_outbound_tail(&source, Some(&patch), measure.clone(), measure.limit())
                .expect("count");
        drop(output);
        drop(hook);
        assert!(calls.get() > 5);
        for fail_at in 0..=calls.get() {
            let seen = Rc::new(Cell::new(0));
            let observed = seen.clone();
            let hook = test_support::install(move |event| {
                if event.phase == Phase::BeforeBuild && fail_at == 0 {
                    return Action::Fail;
                }
                if event.phase == Phase::BeforeAllocation {
                    observed.set(observed.get() + 1);
                    assert!(event.used >= event.charged);
                    if observed.get() == fail_at {
                        return Action::Fail;
                    }
                }
                Action::Continue
            });
            assert!(matches!(
                PayloadJson::try_outbound_tail(
                    &source,
                    Some(&patch),
                    measure.clone(),
                    measure.limit()
                ),
                Err(TokenError::Unavailable)
            ));
            assert_eq!(measure.used(), 0);
            assert_eq!(source.to_string(), source_before);
            assert_eq!(patch.to_string(), patch_before);
            drop(hook);
        }
    }
}

#[cfg(test)]
mod namespace_tests {
    use super::*;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};
    fn fixture() -> Value {
        json!({"model":"synthetic", "tools":[{"type":"namespace","name":" ns ","tools":[
            {"description":"first","type":"function","name":" work ","parameters":{"z":-0.0,"a":[1,2]}}
        ]}], "input":[{"namespace":"ns","type":"function_call","name":"work","last":"tail"}],
        "tool_choice":{"namespace":"ns","name":"work","last":"tail"}})
    }
    fn compare(source: &Value) {
        let before = serde_json::to_vec(source).expect("source");
        let mut legacy = source.clone();
        let changed = crate::proxy::providers::transform_codex_responses_namespace::flatten_request_namespaces(&mut legacy).expect("legacy");
        let budget = PayloadBudget::with_limit(16 * 1024 * 1024);
        let output = PayloadJson::try_namespace_body(source, budget.clone(), budget.limit())
            .expect("candidate");
        assert_eq!(output.is_some(), changed);
        if let Some(output) = output {
            assert_eq!(
                serde_json::to_vec(output.as_value()).expect("output"),
                serde_json::to_vec(&legacy).expect("legacy"),
                "source={source}"
            );
        }
        assert_eq!(serde_json::to_vec(source).expect("unchanged"), before);
        assert_eq!(budget.used(), 0);
    }
    #[test]
    fn guarded_namespace_projection_matches_legacy_exact_bytes_and_quirks() {
        compare(&fixture());
        for (namespace, name) in [
            ("n", "f"),
            ("", "f"),
            ("  ", "f"),
            ("中文空间", "工具名称"),
            ("x", "y"),
        ] {
            for long in [false, true] {
                let namespace = if long {
                    namespace.repeat(40)
                } else {
                    namespace.into()
                };
                let name = if long { name.repeat(40) } else { name.into() };
                let child = json!({"name":name,"type":"function","schema":{"signed":-0.0}});
                let mut source = json!({"tools":[{"name":namespace,"type":"namespace","children":[child.clone(),child]}],
                    "input":{"wrapper":[{"namespace":namespace,"name":name,"type":"function_call","nested":{"namespace":namespace,"name":name,"type":"function_call"}}]},
                    "tool_choice":{"namespace":namespace,"name":name,"type":"function"}});
                compare(&source);
                source["tool_choice"] = json!({"type":"namespace","secret":"synthetic"});
                compare(&source);
                source["tool_choice"] = json!([{"namespace":namespace,"name":name}]);
                compare(&source);
                source["tools"][0]["tools"] = json!(false);
                compare(&source);
            }
        }
        for tools in [
            json!([]),
            json!([{"type":"function","name":"plain"}]),
            json!(null),
        ] {
            compare(&json!({"tools":tools}));
        }
        compare(
            &json!({"tools":[{"type":"namespace","name":"n","tools":[{}, {"type":"function","name":""}, {"type":"custom","name":"f"}]}]}),
        );
        compare(
            &json!({"tools":[{"type":"function","name":"plain"},{"type":"namespace","name":"n","tools":[{"type":"function","name":"f","first":1},{"type":"function","name":"f","second":2}]},{"type":"custom","name":"last"}]}),
        );
        compare(
            &json!({"tools":[{"type":"function","name":"__f"},{"type":"namespace","name":"","tools":[{"type":"function","name":"f"}]}]}),
        );
    }
    #[test]
    fn guarded_namespace_stack_names_match_legacy_bytes() {
        for namespace in ["", "x", "中文空间", "𐀀", &"n".repeat(80)] {
            for length in 0..100 {
                for unit in ["y", "界", "𐀀"] {
                    let name = unit.repeat(length);
                    let stack = StackToolName::new(namespace, &name).expect("name");
                    assert_eq!(
                        stack.as_str(),
                        crate::proxy::providers::transform_codex_chat::flatten_namespace_tool_name(
                            namespace, &name
                        )
                    );
                    assert!(stack.as_str().len() <= 64);
                }
            }
        }
    }
    #[test]
    fn guarded_namespace_collisions_are_transactional_and_fixed() {
        for tools in [
            json!([{"type":"function","name":" n__f "},{"type":"namespace","name":"n","tools":[{"type":"function","name":"f"}]}]),
            json!([{"type":"namespace","name":"a__b","tools":[{"type":"function","name":"c"}]},{"type":"namespace","name":"a","tools":[{"type":"function","name":"b__c"}]}]),
        ] {
            let source = json!({"tools":tools});
            let before = source.to_string();
            let mut legacy = source.clone();
            assert!(crate::proxy::providers::transform_codex_responses_namespace::flatten_request_namespaces(&mut legacy).is_err());
            let budget = PayloadBudget::with_limit(1024 * 1024);
            assert!(matches!(
                PayloadJson::try_namespace_body(&source, budget.clone(), budget.limit()),
                Err(TokenError::RedactionFailed)
            ));
            assert_eq!(source.to_string(), before);
            assert_eq!(budget.used(), 0);
        }
    }
    #[test]
    fn guarded_namespace_exact_capacity_plan_overlap_and_independent_candidates() {
        let source = fixture();
        let budget = PayloadBudget::with_limit(1024 * 1024);
        let plan = NamespacePlan::new(&source, budget.clone())
            .expect("plan")
            .expect("namespace");
        let plan_charge = budget.used();
        assert!(plan_charge > 0);
        let output = PayloadJson::try_namespace_body(&source, budget.clone(), budget.limit())
            .expect("measure")
            .expect("candidate");
        let charge = budget.used() - plan_charge;
        drop(output);
        drop(plan);
        assert_eq!(budget.used(), 0);
        for (limit, local, success) in [
            (plan_charge + charge, charge, true),
            (plan_charge + charge - 1, charge, false),
            (plan_charge + charge, charge - 1, false),
        ] {
            let budget = PayloadBudget::with_limit(limit);
            let builds = Rc::new(Cell::new(0));
            let seen = builds.clone();
            let hook = test_support::install(move |event| {
                if event.phase == test_support::Phase::BeforeBuild {
                    seen.set(seen.get() + 1);
                }
                test_support::Action::Continue
            });
            let result = PayloadJson::try_namespace_body(&source, budget.clone(), local);
            assert_eq!(result.is_ok(), success);
            assert_eq!(builds.get(), usize::from(success));
            drop(result);
            drop(hook);
            assert_eq!(budget.used(), 0);
        }
        let original = PayloadJson::try_from_value(&source, budget.clone(), budget.limit())
            .expect("owned source");
        let original_charge = budget.used();
        let first =
            PayloadJson::try_namespace_body(original.as_value(), budget.clone(), budget.limit())
                .expect("first")
                .expect("candidate");
        let second =
            PayloadJson::try_namespace_body(original.as_value(), budget.clone(), budget.limit())
                .expect("second")
                .expect("candidate");
        assert_eq!(budget.used(), original_charge + 2 * charge);
        assert_ne!(
            first.as_value()["model"].as_str().expect("model").as_ptr(),
            second.as_value()["model"].as_str().expect("model").as_ptr()
        );
        drop(first);
        assert_eq!(budget.used(), original_charge + charge);
        drop(second);
        drop(original);
        assert_eq!(budget.used(), 0);
    }
    #[test]
    fn guarded_namespace_all_candidate_allocations_roll_back() {
        use test_support::{Action, Phase};
        let source = fixture();
        let before = source.to_string();
        let budget = PayloadBudget::with_limit(1024 * 1024);
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let hook = test_support::install(move |event| {
            if event.phase == Phase::BeforeAllocation {
                seen.set(seen.get() + 1);
            }
            Action::Continue
        });
        drop(
            PayloadJson::try_namespace_body(&source, budget.clone(), budget.limit())
                .expect("count"),
        );
        drop(hook);
        assert!(calls.get() > 10);
        for fail_at in 0..=calls.get() + 1 {
            let count = calls.get();
            let seen = Rc::new(Cell::new(0));
            let observed = seen.clone();
            let hook = test_support::install(move |event| {
                assert!(
                    event.used > event.charged,
                    "plan remains charged while candidate builds"
                );
                if (event.phase == Phase::BeforeBuild && fail_at == 0)
                    || (event.phase == Phase::AfterBuild && fail_at == count + 1)
                {
                    return Action::Fail;
                }
                if event.phase == Phase::BeforeAllocation {
                    observed.set(observed.get() + 1);
                    if observed.get() == fail_at {
                        return Action::Fail;
                    }
                }
                Action::Continue
            });
            assert!(matches!(
                PayloadJson::try_namespace_body(&source, budget.clone(), budget.limit()),
                Err(TokenError::Unavailable)
            ));
            drop(hook);
            assert_eq!(budget.used(), 0);
            assert_eq!(source.to_string(), before);
        }
    }
    #[test]
    fn guarded_namespace_no_namespace_has_no_plan_or_candidate() {
        let budget = PayloadBudget::with_limit(0);
        for source in [
            json!({}),
            json!({"tools":[{"type":"function","name":"plain"}]}),
            json!(null),
        ] {
            assert!(PayloadJson::try_namespace_body(&source, budget.clone(), 0)
                .expect("no namespace")
                .is_none());
            assert_eq!(budget.used(), 0);
        }
    }
}

#[cfg(test)]
mod namespace_plan_rollback_tests {
    use super::*;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};
    #[test]
    fn guarded_namespace_plan_each_backing_allocation_refuses_without_candidate() {
        use crate::proxy::security::payload_metadata::test_support::{
            self as metadata, Action, Phase,
        };
        let source = json!({"tools":[{"type":"function","name":"plain"},{"type":"namespace","name":"ns","tools":(0..19).map(|index|json!({"type":"function","name":format!("f{index}")})).collect::<Vec<_>>()}]});
        let budget = PayloadBudget::with_limit(1024 * 1024);
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let hook = metadata::install(move |event| {
            if event.phase == Phase::BeforeAllocation {
                seen.set(seen.get() + 1);
            }
            Action::Continue
        });
        drop(
            PayloadJson::try_namespace_body(&source, budget.clone(), budget.limit())
                .expect("count"),
        );
        drop(hook);
        assert!(calls.get() >= 10);
        for fail_at in 1..=calls.get() {
            let seen = Rc::new(Cell::new(0));
            let observed = seen.clone();
            let hook = metadata::install(move |event| {
                if event.phase == Phase::BeforeAllocation {
                    observed.set(observed.get() + 1);
                    if observed.get() == fail_at {
                        return Action::Fail;
                    }
                }
                Action::Continue
            });
            let builds = Rc::new(Cell::new(0));
            let observed = builds.clone();
            let build_hook = test_support::install(move |event| {
                if event.phase == test_support::Phase::BeforeBuild {
                    observed.set(observed.get() + 1);
                }
                test_support::Action::Continue
            });
            assert!(matches!(
                PayloadJson::try_namespace_body(&source, budget.clone(), budget.limit()),
                Err(TokenError::Unavailable)
            ));
            drop(build_hook);
            drop(hook);
            assert_eq!(builds.get(), 0);
            assert_eq!(budget.used(), 0);
        }
    }
    #[test]
    fn guarded_namespace_history_remove_order_and_stop_semantics_match_legacy() {
        for position in 0..5 {
            for name_position in 0..5 {
                let mut item = serde_json::Map::new();
                for index in 0..5 {
                    if index == position {
                        item.insert("namespace".into(), json!(" ns "));
                    }
                    if index == name_position {
                        item.insert("name".into(), json!(" f "));
                    }
                    item.insert(format!("k{index}"), json!(-0.0));
                }
                item.insert("type".into(), json!("function_call"));
                item.insert(
                    "nested".into(),
                    json!({"type":"function_call","namespace":"ns","name":"f"}),
                );
                let body = json!({"tools":[{"type":"namespace","name":"ns","tools":[{"type":"function","name":"f"}]}],"input":[{"nested":[item.clone()]}],"tool_choice":item});
                let mut legacy = body.clone();
                crate::proxy::providers::transform_codex_responses_namespace::flatten_request_namespaces(&mut legacy).expect("legacy");
                let budget = PayloadBudget::with_limit(1024 * 1024);
                let output = PayloadJson::try_namespace_body(&body, budget.clone(), budget.limit())
                    .expect("candidate")
                    .expect("namespace");
                assert_eq!(
                    serde_json::to_vec(output.as_value()).expect("output"),
                    serde_json::to_vec(&legacy).expect("legacy")
                );
                drop(output);
                assert_eq!(budget.used(), 0);
            }
        }
    }
}

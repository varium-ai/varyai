//! Provider adapter for `varyai_intent_core::routing::model_context`.

pub use varyai_intent_core::routing::model_context::*;

use crate::provider::Provider;
#[cfg(test)]
use serde_json::json;
use std::collections::BTreeMap;

pub fn enrich(providers: &mut [Provider], catalog: &Catalog) {
    for provider in providers {
        let official = super::catalog::official_source(provider);
        enrich_settings(&mut provider.settings_config, official, catalog);
    }
}

pub(super) async fn prepare(providers: &mut [Provider], refresh: bool) {
    #[cfg(any(test, feature = "test-support"))]
    let catalog = {
        let _ = refresh;
        Catalog::default()
    };
    #[cfg(not(any(test, feature = "test-support")))]
    let catalog = catalog_at(
        crate::config::get_app_config_dir().join("routing-model-context.json"),
        refresh,
    )
    .await;
    enrich(providers, &catalog);
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;
    use super::super::context::Metadata;

    #[test]
    fn normalized_lookups_preserve_exact_facts_and_conservative_capacity_collisions() {
        let catalog = Catalog {
            windows: BTreeMap::from([
                ("Model_A".into(), 128000),
                ("model-a".into(), 256000),
                ("model_a".into(), 512000),
            ]),
            facts: BTreeMap::from([
                (
                    "Model_A".into(),
                    TemplateFacts {
                        output_price: Some(1.0),
                        ..Default::default()
                    },
                ),
                (
                    "model-a".into(),
                    TemplateFacts {
                        output_price: Some(2.0),
                        ..Default::default()
                    },
                ),
            ]),
            ..Default::default()
        };
        let serialized = serde_json::to_value(&catalog).unwrap();
        for _ in 0..2 {
            assert_eq!(catalog.window("Model_A"), Some(128000));
            assert_eq!(catalog.window("vendor/model-a"), Some(256000));
            assert_eq!(catalog.window("vendor/MODEL A"), Some(128000));
            assert_eq!(catalog.window("model-a[1m]"), Some(1000000));
            assert_eq!(catalog.window("unheard-of[1m]"), None);
            assert_eq!(
                catalog.facts("vendor/model-a").unwrap().output_price,
                Some(2.0)
            );
            assert_eq!(
                catalog.facts("vendor/MODEL A").unwrap().output_price,
                Some(1.0)
            );
            assert!(catalog.facts("unknown").is_none());
        }
        assert_eq!(serde_json::to_value(&catalog).unwrap(), serialized);
    }

    #[test]
    fn existing_bare_model_rows_get_verified_efforts_without_reimport_or_catalog_network() {
        let mut relay = Provider::with_id(
            "fixture".into(),
            "Synthetic".into(),
            json!({"modelCatalog":{"models":[
                {"model":"gpt-6.1-sol"},
                {"model":"gpt-5.6-luna","modelPreferences":{"reasoningLevels":[]}},
                {"model":"gpt-reserve"}
            ]}}),
            None,
        );
        let saved = relay.settings_config.clone();
        let catalog = Catalog::default();
        enrich(std::slice::from_mut(&mut relay), &catalog);
        let capability = super::super::effort::Capability::for_provider(&relay, "gpt-6.1-sol");
        assert_eq!(capability.levels, ["low", "medium", "high", "xhigh", "max"]);
        assert!(super::super::effort::Capability::for_provider(&relay, "gpt-5.6-luna").reasonless);
        assert!(
            super::super::effort::Capability::for_provider(&relay, "gpt-reserve")
                .levels
                .is_empty()
        );
        assert_eq!(relay.settings_config["modelCatalog"], saved["modelCatalog"]);

        let mut official = Provider::with_id(
            "official".into(),
            "Synthetic account".into(),
            json!({"modelCatalog":{"models":[
                {"model":"gpt-6.1-sol"},
                {"model":"gpt-5.6-luna","supported_reasoning_levels":[]},
                {"model":"gpt-reserve"}
            ]}}),
            None,
        );
        official.category = Some("official".into());
        enrich(std::slice::from_mut(&mut official), &catalog);
        let capability = super::super::effort::Capability::for_provider(&official, "gpt-6.1-sol");
        assert_eq!(capability.levels, ["low", "medium", "high", "xhigh", "max"]);
        assert!(
            super::super::effort::Capability::for_provider(&official, "gpt-5.6-luna")
                .levels
                .is_empty()
        );
        assert!(
            super::super::effort::Capability::for_provider(&official, "gpt-reserve")
                .levels
                .is_empty()
        );
        assert_eq!(
            official.settings_config["modelCatalog"]["models"]
                .as_array()
                .map(Vec::len),
            Some(3)
        );
        assert!(official
            .settings_config
            .pointer("/routingContext/models/gpt-6.1-sol")
            .is_none());
    }
    #[test]
    fn public_reasoning_prefers_makers_and_does_not_double_count_canonical_ids() {
        let catalog = parse(&json!({
            "lab":{"models":{"known":{"canonical_model_id":"lab/known","reasoning_options":[{"type":"effort","values":["high"]}]}}},
            "relay":{"models":{"lab/known":{"reasoning_options":[{"type":"effort","values":["low"]}]}}},
            "relay2":{"models":{"known":{"reasoning_options":[{"type":"effort","values":["low"]}]}}},
            "relay3":{"models":{"tied":{"canonical_model_id":"lab/tied","reasoningLevels":["high"]}}},
            "relay4":{"models":{"tied":{"reasoningLevels":["low"]}}}
        }));
        assert_eq!(
            catalog.capabilities["known"]["reasoningLevels"],
            json!(["high"])
        );
        assert!(!catalog.capabilities.contains_key("tied"));
    }
    #[test]
    fn public_reasoning_fills_unknown_models_but_keeps_vendor_and_user_declarations() {
        let catalog = parse(&json!({"lab":{"models":{
            "known":{"canonical_model_id":"lab/known","reasoning":true,"reasoning_options":[{"type":"effort","values":["low","high"]}]},
            "toggle":{"canonical_model_id":"lab/toggle","reasoning":true,"reasoning_options":[]}
        }}}));
        let mut provider = Provider::with_id(
            "fixture".into(),
            "Fixture".into(),
            json!({"modelCatalog":{"models":[
                {"model":"vendor/known"},
                {"model":"custom","modelPreferences":{"sameAs":"known","reasoningLevels":["high"]}},
                {"model":"quiet","modelPreferences":{"sameAs":"known","reasoningLevels":[]}},
                {"model":"limited","reasoningLevels":[],"modelPreferences":{"sameAs":"known"}},
                {"model":"toggle"}, {"model":"unknown"}
            ]}}),
            None,
        );
        let saved = provider.settings_config["modelCatalog"].clone();
        enrich(std::slice::from_mut(&mut provider), &catalog);
        let capability = |model| super::super::effort::Capability::for_provider(&provider, model);
        assert_eq!(capability("vendor/known").levels, ["low", "high"]);
        assert_eq!(capability("custom").levels, ["high"]);
        assert!(capability("quiet").reasonless);
        assert!(capability("limited").levels.is_empty());
        assert_eq!(
            capability("toggle").levels,
            ["none", "low", "medium", "high", "xhigh", "max"]
        );
        assert!(capability("toggle").thinks());
        assert!(!capability("unknown").thinks());
        assert_eq!(provider.settings_config["modelCatalog"], saved);
    }
    #[test]
    fn explicit_equivalence_fills_unknown_facts_without_overwriting_wire_ids_or_declared_limits() {
        let catalog = parse(
            &json!({"lab":{"models":{"canonical":{"canonical_model_id":"lab/canonical","cost":{"output":10},"limit":{"context":1000000},"reasoning":true,"modalities":{"input":["text","image"]}}}}}),
        );
        let mut provider = Provider::with_id(
            "fixture".into(),
            "Synthetic".into(),
            json!({"modelCatalog":{"models":[
                {"model":"relay-exact","modelPreferences":{"sameAs":"canonical"}},
                {"model":"relay-limited","contextWindow":128000,"modelPreferences":{"sameAs":"canonical","images":false,"reasoningLevels":[]}}
            ]}}),
            None,
        );
        enrich(std::slice::from_mut(&mut provider), &catalog);
        assert_eq!(
            provider.settings_config["modelCatalog"]["models"][0]["model"],
            "relay-exact"
        );
        assert_eq!(
            Metadata::for_provider(&provider.settings_config, "relay-exact").context_window,
            Some(1000000)
        );
        assert_eq!(
            Metadata::for_provider(&provider.settings_config, "relay-limited").context_window,
            Some(128000)
        );
        assert_eq!(
            provider.settings_config["routingModelFacts"]["relay-exact"]["images"],
            true
        );
        assert_eq!(
            provider.settings_config["routingModelFacts"]["relay-limited"]["images"],
            false
        );
        assert_eq!(
            provider.settings_config["routingModelFacts"]["relay-limited"]["reasoning"],
            false
        );
    }
    #[test]
    fn template_facts_choose_the_makers_price_without_using_a_relays_free_tier() {
        let catalog = parse(&json!({
            "relay":{"models":{"lab/large":{"canonical_model_id":"lab/large","cost":{"output":0},"release_date":"2026-01-01"}}},
            "lab":{"models":{"large":{"canonical_model_id":"lab/large","cost":{"input":3,"output":15},"release_date":"2026-01-01","reasoning":true,"modalities":{"input":["text","image"]}}}},
            "lab-plan":{"models":{"large":{"canonical_model_id":"lab/large","cost":{"output":0}}}}
        }));
        let mut provider = Provider::with_id(
            "fixture".into(),
            "Synthetic".into(),
            json!({"modelCatalog":{"models":[{"model":"lab/large","pricing":{"output":0}}]}}),
            None,
        );
        enrich(std::slice::from_mut(&mut provider), &catalog);
        let facts = &provider.settings_config["routingModelFacts"]["lab/large"];
        assert_eq!(facts["outputPrice"], 15.0);
        assert_eq!(facts["maker"], true);
        assert_eq!(facts["released"], "2026-01-01");
        assert_eq!(facts["images"], true);
        assert_eq!(facts["reasoning"], true);
        assert!(facts.get("canonical_model_id").is_none());
    }
    #[test]
    fn public_catalog_uses_input_bounded_by_context_and_fills_only_missing_facts() {
        let catalog = parse(&json!({"fixture":{"models":{
            "model-a":{"limit":{"input":922000,"context":1000000}},
            "model-b":{"limit":{"input":272000,"context":128000}},
            "invalid":{"limit":{"context":512}}
        }}}));
        assert_eq!(catalog.window("vendor/model-a"), Some(922000));
        assert_eq!(catalog.window("vendor/model-a(high)"), Some(922000));
        assert_eq!(catalog.window("model-a[1m]"), Some(1000000));
        assert_eq!(catalog.window("unheard-of[1m]"), None);
        assert_eq!(catalog.window("model-b"), Some(128000));
        assert_eq!(catalog.window("invalid"), None);
        assert_eq!(catalog.window("unheard-of"), None);
        let mut provider = Provider::with_id(
            "fixture".into(),
            "Fixture".into(),
            json!({"modelCatalog":{"models":[{"model":"model-a","contextWindow":500000},{"model":"model-b"}]}}),
            None,
        );
        enrich(std::slice::from_mut(&mut provider), &catalog);
        assert_eq!(
            Metadata::for_provider(&provider.settings_config, "model-a").context_window,
            Some(500000)
        );
        assert_eq!(
            Metadata::for_provider(&provider.settings_config, "model-b").context_window,
            Some(128000)
        );
        assert!(provider.settings_config["modelCatalog"]["models"][1]
            .get("contextWindow")
            .is_none());
    }
}

fn editor_windows(ids: &[String], cached: &Catalog, fallback: &Catalog) -> BTreeMap<String, u64> {
    ids.iter()
        .filter_map(|id| {
            cached
                .window(id)
                .or_else(|| fallback.window(id))
                .map(|n| (id.clone(), n))
        })
        .collect()
}

/// Read public capacity facts without refreshing accounts or changing saved model selections.
pub async fn model_windows(ids: &[String]) -> BTreeMap<String, u64> {
    static FALLBACK: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
    let fallback = FALLBACK.get_or_init(|| Catalog {
        windows: serde_json::from_str(include_str!("../../resources/model-context-windows.json"))
            .unwrap_or_default(),
        ..Catalog::default()
    });
    #[cfg(not(any(test, feature = "test-support")))]
    let cached = catalog_at(
        crate::config::get_app_config_dir().join("routing-model-context.json"),
        false,
    )
    .await;
    #[cfg(any(test, feature = "test-support"))]
    let cached = Catalog::default();
    editor_windows(ids, &cached, fallback)
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod editor_window_tests {
    use super::*;
    #[test]
    fn capacity_observation_prefers_recent_facts_and_never_invents_unknowns() {
        let cached = Catalog {
            windows: BTreeMap::from([("known".into(), 128_000)]),
            ..Catalog::default()
        };
        let fallback = Catalog {
            windows: BTreeMap::from([("known".into(), 1_000_000), ("long".into(), 1_048_576)]),
            ..Catalog::default()
        };
        let ids = ["known", "vendor/Long", "unknown"].map(str::to_owned);
        let result = editor_windows(&ids, &cached, &fallback);
        assert_eq!(result.get("known"), Some(&128_000));
        assert_eq!(result.get("vendor/Long"), Some(&1_048_576));
        assert!(!result.contains_key("unknown"));
    }
    #[tokio::test]
    async fn id_only_relay_models_resolve_the_public_capacity_snapshot() {
        let ids = [
            "deepseek-ai/DeepSeek-V4.1-Flash",
            "zai-org/GLM-5.3",
            "zai-org/GLM-5.3-Flash",
            "synthetic-unknown",
        ]
        .map(str::to_owned);
        let windows = model_windows(&ids).await;
        for id in &ids[..3] {
            assert!(
                windows.get(id).is_some_and(|n| *n >= 1_000_000),
                "missing public capacity"
            );
        }
        assert!(!windows.contains_key(&ids[3]));
    }
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod kin_capability_tests {
    use super::*;

    #[test]
    fn versionless_collapses_numeric_and_v_prefixed_versions_only() {
        assert_eq!(
            versionless(&super::super::discovery::same_model("gpt-6.2-sol")).as_deref(),
            Some("gpt-#-sol")
        );
        assert_eq!(
            versionless(&super::super::discovery::same_model("mimo-v2.7-flash")).as_deref(),
            Some("mimo-#-flash")
        );
        assert_eq!(
            versionless(&super::super::discovery::same_model("claude-sonnet-4.6")).as_deref(),
            Some("claude-sonnet-#")
        );
        assert_eq!(
            versionless(&super::super::discovery::same_model("gpt-4o")),
            None
        );
        assert_eq!(
            versionless(&super::super::discovery::same_model("o3-mini")),
            None
        );
    }

    #[test]
    fn kin_capability_borrows_newest_reasoning_levels_without_leaking_other_fields() {
        let catalog = Catalog {
            facts: BTreeMap::from([
                (
                    "gpt-6.1-sol".into(),
                    TemplateFacts {
                        released: "2026-10-01".into(),
                        ..Default::default()
                    },
                ),
                (
                    "gpt-6.2-sol".into(),
                    TemplateFacts {
                        released: "2026-11-10".into(),
                        ..Default::default()
                    },
                ),
            ]),
            capabilities: BTreeMap::from([
                (
                    super::super::discovery::same_model("gpt-6.1-sol"),
                    json!({
                        "reasoning": true,
                        "reasoningLevels": ["low", "medium", "high"],
                    }),
                ),
                (
                    super::super::discovery::same_model("gpt-6.2-sol"),
                    json!({
                        "reasoning": true,
                        "reasoningLevels": ["none", "low", "medium", "high", "xhigh", "max"],
                        "defaultReasoningLevel": "medium",
                        "service_tiers": ["priority"],
                        "maxOutputTokens": 64000,
                    }),
                ),
                (
                    super::super::discovery::same_model("gpt-5"),
                    json!({
                        "reasoning": true,
                        "reasoningLevels": ["low", "medium", "high"],
                    }),
                ),
            ]),
            ..Catalog::default()
        };

        let mut provider = Provider::with_id(
            "relay".into(),
            "Relay".into(),
            json!({
                "modelCatalog": {
                    "models": [
                        {"model": "gpt-6.3-sol"},
                        {"model": "gpt-4o"},
                    ]
                }
            }),
            None,
        );
        enrich(std::slice::from_mut(&mut provider), &catalog);

        let public = &provider.settings_config["routingPublicCapabilities"];
        assert_eq!(
            public["gpt-6.3-sol"],
            json!({
                "reasoning": true,
                "reasoningLevels": ["none", "low", "medium", "high", "xhigh", "max"],
                "defaultReasoningLevel": "medium",
            })
        );
        assert!(public.get("gpt-4o").is_none());
    }
}

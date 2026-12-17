pub use varyai_agent_configs::speed::*;

#[cfg(test)]
mod tests {
    use crate::services::intent_routing::effort::Capability;
    use serde_json::json;

    #[test]
    fn unsupported_ultrafast_falls_back_only_when_priority_is_supported() {
        let cases = [
            (json!({}), "gpt-6.1-sol", "ultrafast", Some("priority")),
            (json!({}), "synthetic-model", "ultrafast", None),
            (
                json!({"service_tiers":[]}),
                "gpt-6.1-sol",
                "ultrafast",
                None,
            ),
            (
                json!({"service_tiers":["priority"]}),
                "synthetic-model",
                "ultrafast",
                Some("priority"),
            ),
            (
                json!({"service_tiers":["priority","ultrafast"]}),
                "gpt-6.1-sol",
                "ultrafast",
                None,
            ),
            (json!({}), "gpt-6.1-sol", "priority", None),
            (json!({}), "gpt-6.1-sol", "synthetic-tier", None),
        ];
        for (entry, model, asked, expected) in cases {
            let capability = Capability::parse(&entry);
            assert_eq!(
                super::fallback_tier(capability.service_tiers.as_deref(), model, asked),
                expected
            );
        }
    }

    #[test]
    fn speed_tiers_survive_discovery_and_saved_declarations() {
        let tiers = json!([
            {"id":"priority","name":"Fast","description":"Higher usage"},
            {"id":"ultrafast","name":"Ultrafast","description":"Highest usage"}
        ]);
        let capability = Capability::parse(&json!({
            "supported_reasoning_levels":["low","high"],
            "service_tiers":tiers,
            "private_extension":"must not be retained"
        }));
        let saved = capability.declaration();
        assert_eq!(saved["service_tiers"], tiers);
        assert_eq!(Capability::parse(&saved), capability);
        assert!(saved.get("private_extension").is_none());
    }

    #[test]
    fn speed_tiers_preserve_an_explicit_empty_declaration() {
        let saved = Capability::parse(&json!({"service_tiers":[]})).declaration();
        assert_eq!(saved["service_tiers"], json!([]));
        assert!(Capability::parse(&json!({}))
            .declaration()
            .get("service_tiers")
            .is_none());
    }
    #[test]
    fn speed_tiers_survive_the_model_discovery_transport() {
        let tiers = json!([{"id":"priority","name":"Fast","description":"Higher usage"}]);
        let model = crate::services::model_fetch::FetchedModel::from_entry(
            "synthetic-model".into(),
            None,
            &json!({"service_tiers":tiers}),
        );
        assert_eq!(model.capability_entry()["service_tiers"], tiers);
    }

    fn session() -> crate::proxy::intent::Session {
        use crate::proxy::intent::{Session, Target};
        let group = super::super::tests::fixture();
        let targets = group
            .members
            .iter()
            .map(|member| Target {
                provider_id: member.provider_id.clone(),
                model: member.model_id.clone(),
                fixed_effort: member.effort.clone(),
                upstream: None,
                effort: Capability::parse(&json!({"service_tiers":[
                    {"id":"priority","name":"Fast","description":"Higher usage"}
                ]})),
                url: "http://127.0.0.1:1/responses"
                    .parse()
                    .expect("synthetic URL"),
                headers: Default::default(),
                official: false,
                credentials: None,
                scheduling: std::sync::Arc::default(),
            })
            .collect();
        Session {
            group,
            targets,
            classifier: None,
            client: reqwest::Client::new(),
            created: std::time::Instant::now(),
            bindings: std::sync::Arc::default(),
        }
    }

    #[test]
    fn speed_tiers_are_shared_by_all_selectable_group_members() {
        let mut group = session();
        assert_eq!(
            group.model_entry("synthetic-group")["service_tiers"][0]["id"],
            "priority"
        );
        group.targets[1].effort = Capability::parse(&json!({"service_tiers":[]}));
        assert_eq!(
            group.model_entry("synthetic-group")["service_tiers"],
            json!([])
        );
        // Hidden/off members must not suppress the active member's capabilities.
        group.group.off = vec![group.group.members[1].id.clone()];
        assert_eq!(
            group.model_entry("synthetic-group")["service_tiers"][0]["id"],
            "priority"
        );
    }

    #[test]
    fn speed_tiers_follow_real_gpt_models_not_the_published_alias() {
        let mut group = session();
        group.group.members.truncate(1);
        group.targets.truncate(1);
        group.group.members[0].model_id = "relay/gpt-6.1-sol-2026-11-01".into();
        group.targets[0].model = group.group.members[0].model_id.clone();
        group.targets[0].effort = Capability::parse(&json!({}));
        assert_eq!(
            group.model_entry("vary-provider/opaque-id")["service_tiers"][0]["id"],
            "priority"
        );
        group.targets[0].effort = Capability::parse(&json!({"service_tiers":[]}));
        assert_eq!(
            group.model_entry("vary-provider/opaque-id")["service_tiers"],
            json!([])
        );
        group.targets[0].model = "synthetic-non-gpt".into();
        group.group.members[0].model_id = group.targets[0].model.clone();
        group.targets[0].effort = Capability::parse(&json!({}));
        assert_eq!(
            group.model_entry("gpt-looking-alias")["service_tiers"],
            json!([])
        );
    }

    #[test]
    fn speed_tiers_are_not_blocked_by_a_reasoning_override() {
        let provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Fixture".into(),
            json!({
                "modelCatalog":{"models":[{"model":"synthetic-model","reasoningLevels":["high"]}]},
                "routingModelCapabilities":{"synthetic-model":{"service_tiers":[
                    {"id":"priority","name":"Fast","description":"Higher usage"}
                ]}}
            }),
            None,
        );
        let saved = Capability::for_provider(&provider, "synthetic-model").declaration();
        assert_eq!(saved["service_tiers"][0]["id"], "priority");
        assert_eq!(saved["reasoningLevels"], json!(["high"]));
    }

    #[test]
    fn speed_tiers_do_not_retain_unknown_fields_or_malformed_ids() {
        let saved = Capability::parse(&json!({"service_tiers":[
            {"id":"priority","name":"Fast","description":"Higher usage","private_extension":"not-persisted"},
            {"id":"synthetic\ninvalid","name":"Invalid"},
            {"id":""},
            {"id":"priority","name":"Duplicate"}
        ]})).declaration();
        assert_eq!(
            saved["service_tiers"],
            json!([
                {"id":"priority","name":"Fast","description":"Higher usage"}
            ])
        );
    }
    #[test]
    fn speed_tiers_accept_legacy_speed_metadata_without_overriding_explicit_tiers() {
        let saved = Capability::parse(&json!({"additional_speed_tiers":["fast"]})).declaration();
        assert_eq!(saved["service_tiers"][0]["id"], "priority");
        let provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Fixture".into(),
            json!({
                "modelCatalog":{"models":[{"model":"gpt-explicitly-disabled","serviceTiers":[]}]},
                "routingPublicCapabilities":{"gpt-explicitly-disabled":{"service_tiers":["priority"]}}
            }),
            None,
        );
        assert_eq!(
            Capability::for_provider(&provider, "gpt-explicitly-disabled").declaration()
                ["service_tiers"],
            json!([])
        );
    }
}

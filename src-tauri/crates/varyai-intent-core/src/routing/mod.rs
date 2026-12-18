//! Standalone intent routing domain types, rules, effort/context metadata,
//! model context catalog, and Codex thread storage.

pub mod client;
pub mod context;
pub mod effort;
pub mod folders;
pub mod model_context;
pub mod model_preferences;
pub mod rules;
pub mod types;

pub use types::*;

#[cfg(test)]
pub(crate) mod tests {
    use super::RoutingGroup;
    use serde_json::json;

    pub(crate) fn fixture() -> RoutingGroup {
        serde_json::from_value(json!({
            "id": "development", "name": "Development", "revision": 0,
            "client": "codex", "enabled": false, "intentRecognitionEnabled": false,
            "members": [
                {"id":"balanced", "providerId":"fixture", "modelId":"balanced-model"},
                {"id":"strong", "providerId":"fixture", "modelId":"strong-model"}
            ],
            "defaultMemberId":"balanced", "fallbackMemberIds":["balanced"],
            "classifierTarget": null, "classificationBudgetMs": 2000,
            "rules": [{"id":"debug", "name":"Debugging", "description":"Diagnose defects", "enabled":true, "targetMemberId":"strong"}]
        }))
        .expect("synthetic group")
    }
}

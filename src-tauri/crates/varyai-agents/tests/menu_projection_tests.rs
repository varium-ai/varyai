//! Menu projection tests requiring registered Agent plugins (`pi`, `qoder`, `workbuddy`).

use serde_json::json;
use std::sync::Arc;
use varyai_backend::{
    provider::Provider,
    proxy::providers::codex_oauth_auth::CodexOAuthManager,
    services::{
        agent_connections,
        intent_routing::{client, effort, menu::prepare},
    },
};

fn provider(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.into(),
        json!({"auth":{"OPENAI_API_KEY":"synthetic"},"apiFormat":"openai_responses","config":"model='shared-model'\nmodel_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.example/v1'\nwire_api='responses'", "modelCatalog":{"models":[{"model":"shared-model","reasoningLevels":["low","medium","high"],"input_modalities":["text","image"]}]}}),
        None,
    )
}

#[tokio::test]
#[serial_test::serial]
async fn provider_model_preferences_reach_every_shared_client(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(CodexOAuthManager::new(dir.path().to_owned()));
    let mut source = provider("a");
    source.settings_config["modelCatalog"]["models"][0]["modelPreferences"] =
        json!({"name":"My model","reasoningLevels":[],"images":false});
    let menu = prepare(manager, vec![source], vec![], None).await?;
    let models = agent_connections::models(&menu);
    let model = models.first().ok_or("missing model")?;
    assert_eq!(model.name, "My model · a");
    assert!(!model.images);
    assert!(model.reasoning_levels.is_empty());
    let pi = agent_connections::pi_model(model);
    assert_eq!(pi["name"], "My model · a");
    assert_eq!(pi["reasoning"], false);
    assert_eq!(pi["input"], json!(["text"]));
    {
        let _agent = varyai_backend::pi_config::test_support::TestAgentDir::at(dir.path());
        let path = varyai_backend::pi_config::get_pi_settings_path()?;
        let original = json!({"enabledModels":["native/model",format!("varyai/{}", model.id)]});
        std::fs::write(&path, original.to_string())?;
        let manager = agent_connections::Manager {
            root: dir.path().join("pi-receipts"),
        };
        let receipt = manager.build("pi", &menu, "http://127.0.0.1:1", &model.id)?;
        manager.install(receipt.clone())?;
        let native: serde_json::Value = serde_json::from_slice(&std::fs::read(
            varyai_backend::pi_config::get_pi_models_path()?,
        )?)?;
        assert_eq!(native["providers"]["varyai"]["models"][0]["id"], model.name);
        assert_eq!(receipt.model_map.get(&model.name), Some(&model.id));
        let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!(settings["defaultModel"], model.name);
        assert_eq!(
            settings["enabledModels"],
            json!(["native/model", format!("varyai/{}", model.name)])
        );
        manager.disconnect("pi")?;
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path)?)?,
            original
        );
    }
    let codex = client::menu_catalog(&menu, "")?;
    assert_eq!(codex["models"][0]["display_name"], model.name);
    varyai_backend::qoder_config::with_test_dir(dir.path(), || -> Result<(), String> {
        let manager = agent_connections::Manager {
            root: dir.path().join("receipts"),
        };
        manager.install(manager.build("qoder", &menu, "http://127.0.0.1:1", &model.id)?)?;
        let config: serde_json::Value = serde_json::from_slice(
            &std::fs::read(varyai_backend::qoder_config::path()).map_err(|_| "fixture read")?,
        )
        .map_err(|_| "fixture JSON")?;
        assert_eq!(
            config["providers"]["varyai"]["models"][0]["displayName"],
            model.name
        );
        assert_eq!(config["providers"]["varyai"]["model"], model.name);
        manager.disconnect("qoder")
    })?;
    let target = &menu
        .groups
        .values()
        .next()
        .ok_or("missing session")?
        .targets[0];
    let wire = effort::adapt_wire(
        br#"{"model":"exact-model","reasoning_effort":"high","messages":[]}"#,
        "openai_chat",
        &target.effort,
    )?;
    let body: serde_json::Value = serde_json::from_slice(&wire)?;
    assert!(body.get("reasoning_effort").is_none());
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn workbuddy_picker_uses_readable_names_and_preserves_distinct_routes(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir()?;
    let oauth = Arc::new(CodexOAuthManager::new(dir.path().to_owned()));
    let mut first = provider("first");
    first.name = "Synthetic supplier".into();
    let mut second = provider("second");
    second.name = first.name.clone();
    let menu = prepare(oauth, vec![first, second], vec![], None).await?;
    let selected = menu.default_model.as_deref().ok_or("missing default")?;
    varyai_backend::workbuddy_config::with_test_dir(
        dir.path(),
        || -> Result<(), Box<dyn std::error::Error>> {
            let path = varyai_backend::workbuddy_config::get_workbuddy_config_path();
            let native = json!({"id":"native","name":"Native","url":"https://synthetic.example/v1/chat/completions","apiKey":"synthetic"});
            for original in [
                json!([native.clone()]),
                json!({"models":[native.clone()],"availableModels":["native"],"theme":"light"}),
            ] {
                std::fs::write(&path, original.to_string())?;
                let manager = agent_connections::Manager {
                    root: dir.path().join("receipts"),
                };
                let receipt = manager.build("workbuddy", &menu, "http://127.0.0.1:1", selected)?;
                manager.install(receipt.clone())?;
                let rows = varyai_backend::workbuddy_config::read_models()?;
                assert_eq!(rows[0], native);
                let expected = [
                    "shared-model · Synthetic supplier (1)",
                    "shared-model · Synthetic supplier (2)",
                ];
                for (row, name) in rows[1..].iter().zip(expected) {
                    assert_eq!(row["name"], name);
                    assert_eq!(row["id"], name);
                    let alias = receipt.model_map.get(name).ok_or("missing route")?;
                    assert!(menu.groups.contains_key(alias));
                    assert_eq!(row["supportsImages"], true);
                    assert_eq!(
                        row["reasoning"]["supportedEfforts"],
                        json!(["low", "medium", "high"])
                    );
                }
                assert_eq!(receipt.model_map.len(), 2);
                assert_eq!(
                    receipt
                        .model_map
                        .values()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                    2
                );
                let installed: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&path)?)?;
                if original.is_object() {
                    assert_eq!(
                        installed["availableModels"],
                        json!(["native", expected[0], expected[1]])
                    );
                    assert_eq!(installed["theme"], "light");
                }
                let refreshed = manager
                    .refresh("workbuddy", &menu, "http://127.0.0.1:1")?
                    .ok_or("missing receipt")?;
                assert_eq!(refreshed.model_map, receipt.model_map);
                assert_eq!(varyai_backend::workbuddy_config::read_models()?, rows);
                manager.disconnect("workbuddy")?;
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path)?)?,
                    original
                );
            }
            Ok(())
        },
    )
}

#![allow(dead_code, unused_imports)]
mod support;

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use varyai_backend::config::atomic_write_private;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::{
    at, build, build_with_token, desktop, desktop_config, harness_credentials, hermes, jsonc,
    model_wire, models, native, parse, preferred_api, projections, put, read, selection, FileEdit,
    Manager, Model, ModelVisibility, Receipt, APPS, CONFLICT, EMPTY, FAILED, INVALID_CONFIG,
};

use std::sync::Arc;

fn contains_label(value: &Value, label: &str) -> bool {
    match value {
        Value::String(value) => value == label,
        Value::Array(values) => values.iter().any(|value| contains_label(value, label)),
        Value::Object(values) => values.values().any(|value| contains_label(value, label)),
        _ => false,
    }
}

#[tokio::test]
#[serial_test::serial]
async fn source_suffix_reaches_every_agent_projection_and_existing_connections(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    let root = tempfile::tempdir()?;
    struct Environment(Vec<(&'static str, Option<std::ffi::OsString>)>);
    impl Drop for Environment {
        fn drop(&mut self) {
            for (key, value) in self.0.drain(..) {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
            let _ = varyai_backend::settings::reload_settings();
        }
    }
    let _environment = Environment(
        [
            "CC_SWITCH_TEST_HOME",
            "HERMES_HOME",
            "LOCALAPPDATA",
            "PI_CODING_AGENT_DIR",
        ]
        .into_iter()
        .map(|key| {
            let previous = std::env::var_os(key);
            std::env::set_var(key, root.path().join(key));
            (key, previous)
        })
        .collect(),
    );
    varyai_backend::settings::reload_settings()?;
    let providers = [("source-a", "Relay A", "Model A"), ("source-b", "Relay B", "Model B")]
        .into_iter()
        .map(|(id, name, model)| {
            varyai_backend::provider::Provider::with_id(
                id.into(),
                name.into(),
                json!({
                    "auth":{"OPENAI_API_KEY":"synthetic-source-key"},
                    "apiFormat":"openai_responses",
                    "config":"model_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'",
                    "modelCatalog":{"models":[{"model":model},{"model":"shared"}]}
                }),
                None,
            )
        })
        .collect();
    let menu = varyai_backend::services::intent_routing::menu::prepare(
        Arc::new(
            varyai_backend::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(
                root.path().join("accounts"),
            ),
        ),
        providers,
        vec![],
        None,
    )
    .await?;
    let catalog = models(&menu);
    for row in &catalog {
        assert_eq!(
            row.name,
            format!(
                "{} · {}",
                row.native_model.as_deref().ok_or("fixture model")?,
                row.group
            )
        );
    }
    let selected = &catalog.first().ok_or("fixture catalog")?.id;
    let codex = varyai_backend::services::intent_routing::client::menu_catalog(&menu, "")?;
    for row in &catalog {
        assert!(
            contains_label(&codex, &row.name),
            "Codex source label missing"
        );
    }
    for app in ["trae", "trae-intl"] {
        let config = projections::client_config(
            &catalog,
            &format!("http://127.0.0.1:1/connections/{app}"),
            "synthetic-source-key",
            selected,
        );
        for row in &catalog {
            assert!(
                contains_label(&config, &row.name),
                "{app} source label missing"
            );
        }
    }
    let mut legacy = menu.clone();
    for entry in legacy.models.values_mut() {
        entry.label = legacy.groups[&entry.alias].targets[0].model.clone();
    }
    for app in APPS.iter().copied().filter(|app| *app != "codex") {
        if app == "claude-desktop" && !cfg!(any(target_os = "macos", target_os = "windows")) {
            continue;
        }
        let config = root.path().join(app).join("config");
        varyai_backend::services::agent_clients::with_test_config(
            &config,
            || -> Result<(), String> {
                let initial = build(app, &menu, "http://127.0.0.1:1", selected)?;
                let mut prior_menu = legacy.clone();
                if app == "pi" {
                    for (key, entry) in &mut prior_menu.models {
                        entry.label = format!("{} (old)", menu.models[key].label);
                    }
                }
                if matches!(app, "workbuddy" | "workbuddy-ai") {
                    for entry in prior_menu.models.values_mut() {
                        entry.label = format!("{} · legacy:{} · Relay", entry.label, entry.label);
                    }
                }
                let mut previous = build(app, &prior_menu, "http://127.0.0.1:1", selected)?;
                if app == "pi" {
                    let old = previous.files[1].installed["defaultModel"]
                        .as_str()
                        .ok_or(FAILED)?;
                    previous.files[1].installed["enabledModels"] =
                        json!(["native/keep", format!("varyai/{old}")]);
                    previous.files[1].write()?;
                }
                if matches!(app, "workbuddy" | "workbuddy-ai") {
                    for file in &previous.files {
                        file.write()?;
                    }
                }
                let mut refreshed = build_with_token(
                    app,
                    &menu,
                    "http://127.0.0.1:1",
                    selected,
                    previous.token.clone(),
                    &ModelVisibility::default(),
                    Some(&previous),
                )?;
                if app == "pi" {
                    selection::preserve(&previous, &mut refreshed)?;
                    let current = &catalog[0].name;
                    assert_eq!(refreshed.files[1].installed["defaultModel"], *current);
                    assert_eq!(
                        refreshed.files[1].installed["enabledModels"],
                        json!(["native/keep", format!("varyai/{current}")])
                    );
                }
                for receipt in [&initial, &refreshed] {
                    if app == "pi" {
                        let rows = receipt.files[0].installed["providers"]["varyai"]["models"]
                            .as_array()
                            .ok_or(FAILED)?;
                        assert_eq!(rows.len(), 4);
                        assert_ne!(catalog[0].group, catalog[2].group);
                        assert_eq!(catalog[0].group, catalog[1].group);
                        assert_eq!(catalog[2].group, catalog[3].group);
                        for (row, model) in rows.iter().zip(&catalog) {
                            assert_eq!(
                                row["id"], model.name,
                                "Pi must show only the current supplier"
                            );
                            assert_eq!(row["name"], row["id"]);
                            assert_eq!(receipt.model_map[&model.name], model.id);
                            assert_eq!(
                                model_wire(
                                    &receipt.model_map,
                                    receipt.visible_models.as_deref(),
                                    &model.id
                                ),
                                model.name
                            );
                        }
                    }
                    for row in &catalog {
                        // Gemini reads display names from the shared discovery endpoint.
                        if app != "gemini" {
                            assert!(
                                receipt
                                    .files
                                    .iter()
                                    .any(|file| contains_label(&file.installed, &row.name)),
                                "{app} source label missing"
                            );
                        }
                    }
                    if matches!(app, "workbuddy" | "workbuddy-ai") {
                        let document = &receipt.files.first().ok_or(FAILED)?.installed;
                        let rows = document
                            .as_array()
                            .or_else(|| document["models"].as_array())
                            .ok_or(FAILED)?;
                        for model in &catalog {
                            let row = rows
                                .iter()
                                .find(|row| row["name"] == model.name)
                                .ok_or(FAILED)?;
                            assert_eq!(
                                row["id"], model.name,
                                "{app} publishes a historical picker ID"
                            );
                            assert_eq!(
                                model_wire(
                                    &receipt.model_map,
                                    receipt.visible_models.as_deref(),
                                    &model.id
                                ),
                                model.name,
                                "{app} discovery must publish the current picker ID"
                            );
                        }
                        assert_eq!(
                            rows.len(),
                            catalog.len(),
                            "{app} exposes historical aliases as extra rows"
                        );
                    }
                }
                for (wire, alias) in &previous.model_map {
                    assert_eq!(
                        refreshed.model_map.get(wire),
                        Some(alias),
                        "{app} lost a historical request alias"
                    );
                }
                if matches!(app, "workbuddy" | "workbuddy-ai") {
                    for file in &refreshed.files {
                        file.write()?;
                    }
                    let repeated = build_with_token(
                        app,
                        &menu,
                        "http://127.0.0.1:1",
                        selected,
                        refreshed.token.clone(),
                        &ModelVisibility::default(),
                        Some(&refreshed),
                    )?;
                    assert_eq!(repeated.model_map, refreshed.model_map);
                    assert_eq!(repeated.visible_models, refreshed.visible_models);
                    assert_eq!(repeated.files[0].installed, refreshed.files[0].installed);
                }
                if app == "deepseek-harness" {
                    let file = refreshed
                        .files
                        .iter()
                        .find(|file| matches!(file.format, Format::Cordis))
                        .ok_or(FAILED)?;
                    let encoded = file
                        .format
                        .encode(file.original.as_deref(), &file.installed)?;
                    let actual = varyai_backend::services::deepseek_harness::parse(&encoded)?;
                    for row in &catalog {
                        assert!(
                            contains_label(&actual, &row.name),
                            "Harness serialized source label missing"
                        );
                    }
                }
                Ok(())
            },
        )?;
    }
    Ok(())
}

#[test]
fn source_suffix_refreshes_display_name_without_replacing_request_identity() {
    let model = Model {
        api: "openai-completions",
        native_model: None,
        output_tokens: None,
        cost: None,
        id: "vary-provider/fixture".into(),
        name: "Model A · Relay A".into(),
        context_window: Some(128000),
        compact_at: None,
        group: "Relay A".into(),
        reasoning_levels: vec!["high".into()],
        reasoning: true,
        default_reasoning_level: Some("high".into()),
        images: true,
        icon: None,
    };
    let mut aliases = BTreeMap::from([("Model A".into(), model.id.clone())]);
    let (projected, selected) =
        projections::named_catalog(std::slice::from_ref(&model), &model.id, &mut aliases);
    assert_eq!(selected, "Model A");
    assert_eq!(projected[0].id, "Model A");
    assert_eq!(projected[0].name, "Model A · Relay A");
    assert_eq!(projected[0].context_window, model.context_window);
    assert_eq!(projected[0].reasoning_levels, model.reasoning_levels);
    assert_eq!(aliases["Model A"], model.id);

    let mut second = model.clone();
    second.id = "vary-provider/second".into();
    aliases.insert("Model B".into(), second.id.clone());
    let (duplicates, _) =
        projections::named_catalog(&[model, second], "vary-provider/fixture", &mut aliases);
    assert_eq!(duplicates[0].id, "Model A");
    assert_eq!(duplicates[1].id, "Model B");
    assert_eq!(duplicates[0].name, "Model A · Relay A");
    assert_eq!(duplicates[1].name, "Model A · Relay A (2)");
}

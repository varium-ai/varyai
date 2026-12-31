#![allow(dead_code, unused_imports)]
mod support;

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::{
    at, build, build_with_token, desktop, models, native, parse, projections, put, read, selection,
    FileEdit, Manager, ModelVisibility, Receipt, APPS, CONFLICT, EMPTY, FAILED, INVALID_CONFIG,
};

#[test]
#[serial_test::serial]
fn unrelated_route_publication_preserves_each_agents_explicit_selection(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir()?;
    struct Home(Option<std::ffi::OsString>);
    impl Drop for Home {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
            let _ = varyai_backend::settings::reload_settings();
        }
    }
    let _home = Home(std::env::var_os("CC_SWITCH_TEST_HOME"));
    std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
    varyai_backend::settings::reload_settings()?;
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let mut menu = support::fixture_menu();
    let original = menu.default_model.clone().ok_or(FAILED)?;
    let session = menu.groups.get(&original).ok_or(FAILED)?.clone();
    for (id, name) in [("second", "Second group"), ("third", "Third group")] {
        let mut group = session.group.clone();
        group.id = id.into();
        group.name = name.into();
        let alias = group.alias();
        menu.models.insert(
            alias.clone(),
            varyai_backend::proxy::intent::MenuModel {
                alias: alias.clone(),
                label: name.into(),
                description: "VaryAI routing group",
                order: menu.models.len(),
            },
        );
        menu.groups.insert(
            alias,
            std::sync::Arc::new(varyai_backend::proxy::intent::Session {
                group,
                targets: session.targets.clone(),
                classifier: None,
                client: reqwest::Client::new(),
                created: std::time::Instant::now(),
                bindings: std::sync::Arc::default(),
            }),
        );
    }
    let chosen = "vary-auto/second";
    let origin = "http://127.0.0.1:9";
    for app in [
        "claude",
        "pi",
        "gemini",
        "opencode",
        "grokbuild",
        "openclaw",
        "hermes",
        "kimi",
        "qwen",
        "zcode",
    ] {
        let initial = manager.build(app, &menu, origin, &original)?;
        let key = initial.token.clone();
        manager.install(initial)?;
        let selected = manager
            .update(app, &menu, origin, Some(chosen))?
            .ok_or(FAILED)?;
        assert_eq!(
            manager.status(app)?.model.as_deref(),
            Some(chosen),
            "{app} explicit model selection"
        );
        let mut revised = menu.clone();
        revised.models.remove("vary-auto/third");
        revised.groups.remove("vary-auto/third");
        for publication in [&revised, &menu] {
            let refreshed = manager.refresh(app, publication, origin)?.ok_or(FAILED)?;
            assert!(
                selected.token == key && refreshed.token == key,
                "{app} selection key"
            );
            assert_eq!(refreshed.model, chosen, "{app} refreshed selection");
            assert_eq!(
                manager.status(app)?.model.as_deref(),
                Some(chosen),
                "{app} visible selection"
            );
            for (old, next) in selected.files.iter().zip(&refreshed.files) {
                for path in selection::paths(app) {
                    let path = path.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>();
                    assert_eq!(
                        at(&old.installed, &path),
                        at(&next.installed, &path),
                        "{app} native selection"
                    );
                }
            }
        }
        manager.disconnect(app)?;
    }
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn explicit_connections_replace_changed_routes_for_all_native_agents(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir()?;
    struct Home(Vec<(&'static str, Option<std::ffi::OsString>)>);
    impl Drop for Home {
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
    let keys = [
        "CC_SWITCH_TEST_HOME",
        "HERMES_HOME",
        "LOCALAPPDATA",
        "KIMI_CODE_HOME",
        "QWEN_HOME",
        "PI_CODING_AGENT_DIR",
    ];
    let _home = Home(
        keys.into_iter()
            .map(|key| (key, std::env::var_os(key)))
            .collect(),
    );
    for key in keys {
        std::env::set_var(key, dir.path().join(key));
    }
    std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
    varyai_backend::settings::reload_settings()?;
    let provider = varyai_backend::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic".into(),
        json!({
            "apiFormat":"openai_responses",
            "auth":{"OPENAI_API_KEY":"synthetic-only"},
            "config":"model_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'",
            "modelCatalog":{"models":[{"model":"first"}]}
        }),
        None,
    );
    let menu = varyai_backend::services::intent_routing::menu::prepare(
        std::sync::Arc::new(
            varyai_backend::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(
                dir.path().join("accounts"),
            ),
        ),
        vec![provider],
        vec![],
        None,
    )
    .await?;
    let selected = menu.default_model.as_deref().ok_or("fixture model")?;
    for &app in APPS.iter().filter(|&&app| app != "codex") {
        let manager = Manager {
            root: dir.path().join(format!("receipts-{app}")),
        };
        #[cfg(not(any(target_os = "macos", windows)))]
        if app == "claude-desktop" {
            assert!(matches!(
                manager.build(app, &menu, "http://127.0.0.1:1", selected),
                Err(error) if error == FAILED
            ));
            assert!(!manager.owns(app));
            continue;
        }
        manager.install(
            manager
                .build(app, &menu, "http://127.0.0.1:1", selected)
                .map_err(|error| format!("{app} initial build: {error}"))?,
        )?;
        let old = manager.load(app)?.ok_or("receipt")?;
        manager.suspend(app)?;
        let manager = Manager {
            root: manager.root.clone(),
        };
        let resumed = manager
            .refresh(app, &menu, "http://127.0.0.1:1")?
            .ok_or("resume")?;
        assert!(
            resumed.token == old.token && !resumed.suspended,
            "{app} resume"
        );
        let reapplied = manager
            .refresh_for_reapply(app, &menu, "http://127.0.0.1:1", selected)?
            .ok_or("missing stable receipt")?;
        assert!(reapplied.token == old.token, "{app} cached credential");
        let mut changed = false;
        for file in &old.files {
            let before = read(&file.path)?.ok_or("installed file")?;
            let edited = before.replace("http://127.0.0.1:1", "http://127.0.0.1:2");
            if edited != before {
                fs::write(&file.path, edited)?;
                changed = true;
            }
        }
        assert!(changed, "{app} fixture must change a route");
        assert!(
            manager
                .refresh_for_reapply(app, &menu, "http://127.0.0.1:3", selected)?
                .is_none(),
            "{app} changed endpoint requires a fresh connection"
        );
        if app == "claude-desktop" {
            // Desktop's external gateway takeover still requires explicit
            // recovery; a passive refresh must defer to it.
            assert!(
                matches!(
                    manager.refresh(app, &menu, "http://127.0.0.1:3"),
                    Err(error) if error == CONFLICT
                ),
                "{app} passive refresh defers to explicit recovery"
            );
        } else {
            // Passive refresh silently merges external changes back instead of
            // surfacing a conflict.
            manager
                .refresh(app, &menu, "http://127.0.0.1:3")
                .map_err(|error| format!("{app} passive refresh: {error}"))?;
            assert!(
                manager.status_with_desktop(app, |_, _| None)?.configured,
                "{app} passive refresh restores connection"
            );
        }
        manager
            .update(app, &menu, "http://127.0.0.1:3", Some(selected))
            .map_err(|error| format!("{app} explicit connect: {error}"))?
            .ok_or("connected receipt")?;
        assert!(
            manager.status_with_desktop(app, |_, _| None)?.configured,
            "{app} explicit connection"
        );
        manager.disconnect(app)?;
        assert!(manager.load(app)?.is_none(), "{app} restored connection");
        // A stale catalog without a receipt is replaced when ownership is recoverable.
        manager.install(manager.build(app, &menu, "http://127.0.0.1:3", selected)?)?;
        assert!(
            manager.load(app)?.is_some_and(|new| new.token != old.token),
            "{app} revoked key"
        );
        fs::remove_file(manager.path(app)?)?;
        if app == "bosagent" {
            assert_eq!(
                manager
                    .build(app, &menu, "http://127.0.0.1:4", selected)
                    .err(),
                Some(CONFLICT.into()),
                "do not reclaim a native credential without a receipt"
            );
            continue;
        }
        manager.install(
            manager
                .build(app, &menu, "http://127.0.0.1:4", selected)
                .map_err(|error| format!("{app} stale catalog: {error}"))?,
        )?;
        assert!(
            manager.status_with_desktop(app, |_, _| None)?.configured,
            "{app} orphan replacement"
        );
        manager.disconnect(app)?;
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn workbuddy_editions_connect_and_restore_independently() -> Result<(), Box<dyn std::error::Error>>
{
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir()?;
    struct Home(Option<std::ffi::OsString>);
    impl Drop for Home {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
            let _ = varyai_backend::settings::reload_settings();
        }
    }
    let _home = Home(std::env::var_os("CC_SWITCH_TEST_HOME"));
    std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
    varyai_backend::settings::reload_settings()?;
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = support::fixture_menu();
    let model = menu.default_model.as_deref().ok_or("fixture model")?;
    let paths = [
        dir.path().join(".workbuddy/models.json"),
        dir.path().join(".workbuddy-ai/models.json"),
    ];
    let original = r#"{"models":[],"custom":"synthetic-user-setting"}"#;
    for path in &paths {
        fs::create_dir_all(path.parent().ok_or("parent")?)?;
        fs::write(path, original)?;
    }
    for (index, app) in ["workbuddy", "workbuddy-ai"].into_iter().enumerate() {
        let receipt = manager.build(app, &menu, "http://127.0.0.1:1", model)?;
        assert_eq!(receipt.files[0].path, paths[index]);
        manager.install(receipt)?;
        let value: Value = serde_json::from_slice(&fs::read(&paths[index])?)?;
        assert_eq!(
            value["models"][0]["url"],
            format!("http://127.0.0.1:1/connections/{app}/v1/chat/completions")
        );
    }
    let domestic = manager.load("workbuddy")?.ok_or("domestic receipt")?;
    let international = manager
        .load("workbuddy-ai")?
        .ok_or("international receipt")?;
    assert!(domestic.token != international.token);
    let international_bytes = fs::read(&paths[1])?;
    manager.disconnect("workbuddy")?;
    assert_eq!(fs::read_to_string(&paths[0])?, original);
    assert_eq!(fs::read(&paths[1])?, international_bytes);
    assert!(manager.status("workbuddy-ai")?.enabled);
    manager.disconnect("workbuddy-ai")?;
    assert_eq!(fs::read_to_string(&paths[1])?, original);
    // Enabling a connection replaces colliding native IDs and retains their
    // original configuration in the receipt for disconnect restoration.
    for (index, app) in ["workbuddy", "workbuddy-ai"].into_iter().enumerate() {
        for array in [true, false] {
            fs::write(&paths[index], "[]")?;
            let stale = manager.build(app, &menu, "http://127.0.0.1:1", model)?;
            let mut rows = stale.files[0]
                .installed
                .as_array()
                .ok_or("model array")?
                .clone();
            if !array {
                rows[0]["vendor"] = json!("Synthetic original");
                rows[0]["apiKey"] = json!("synthetic-original");
                rows[0]["url"] = json!("https://synthetic.invalid/v1/chat/completions");
            }
            rows.push(json!({"id":"synthetic-unrelated","url":"https://synthetic.invalid/v1","apiKey":"synthetic-private"}));
            let baseline = if array {
                json!(rows)
            } else {
                json!({"models":rows,"availableModels":[rows[0]["id"],"synthetic-unrelated"],"custom":true})
            };
            let original_bytes = serde_json::to_vec(&baseline)?;
            fs::write(&paths[index], &original_bytes)?;
            assert!(manager.load(app)?.is_none());
            let receipt = manager.build(app, &menu, "http://127.0.0.1:2", model)?;
            let token = receipt.token.clone();
            manager.install(receipt)?;
            assert!(manager.status_with_desktop(app, |_, _| None)?.enabled);
            let live: Value = serde_json::from_slice(&fs::read(&paths[index])?)?;
            assert_eq!(live.is_array(), array);
            let models = if array { &live } else { &live["models"] };
            let models = models.as_array().ok_or("installed models")?;
            assert_eq!(models.len(), rows.len());
            let native = rows.last().ok_or("native row")?;
            assert!(models.iter().any(|row| row == native));
            assert!(models
                .iter()
                .filter(|row| row["id"] != "synthetic-unrelated")
                .all(|row| {
                    row["apiKey"] == token
                        && row["url"]
                            == format!("http://127.0.0.1:2/connections/{app}/v1/chat/completions")
                }));
            if !array {
                assert_eq!(live["availableModels"], baseline["availableModels"]);
                assert_eq!(live["custom"], true);
            }
            manager.disconnect(app)?;
            assert!(fs::read(&paths[index])? == original_bytes);
        }
        fs::write(&paths[index], original)?;
    }
    varyai_backend::workbuddy_config::with_test_dir(paths[1].parent().ok_or("parent")?, || {
        assert!(
            matches!(manager.build("workbuddy-ai", &menu, "http://127.0.0.1:1", model), Err(error) if error == CONFLICT)
        );
    });
    let mut legacy = manager.build("workbuddy", &menu, "http://127.0.0.1:1", model)?;
    legacy.files[0].path = paths[1].clone();
    manager.install(legacy)?;
    assert!(
        matches!(manager.build("workbuddy-ai", &menu, "http://127.0.0.1:1", model), Err(error) if error == CONFLICT)
    );
    manager.disconnect("workbuddy")?;
    assert_eq!(fs::read_to_string(&paths[1])?, original);
    Ok(())
}
#[test]
fn zcode_detects_a_missing_native_rule_array_even_when_it_was_not_written_by_vary(
) -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let path = dir.path().join("provider_config.json");
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = support::fixture_menu();
    let model = menu.default_model.as_deref().ok_or(FAILED)?;
    let origin = "http://127.0.0.1:9";
    let original = json!({"schemaVersion":1,"config":{
        "providerConfigRules":{"providerRules":[]},
        "modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}
    }});
    fs::write(&path, original.to_string()).map_err(|_| FAILED)?;
    varyai_backend::services::agent_clients::with_test_config(&path, || {
        manager.install(manager.build("zcode", &menu, origin, model)?)?;
        let mut live = parse(read(&path)?.as_deref())?;
        live["config"]["modelConfigRules"]
            .as_object_mut()
            .ok_or(FAILED)?
            .remove("manualProviderModelRules");
        fs::write(&path, live.to_string()).map_err(|_| FAILED)?;
        assert!(
            manager
                .status_with_desktop("zcode", |_, _| None)?
                .recovery_pending
        );
        manager
            .update("zcode", &menu, origin, Some(model))?
            .ok_or(FAILED)?;
        assert!(
            manager
                .status_with_desktop("zcode", |_, _| None)?
                .configured
        );
        manager.disconnect("zcode")?;
        assert!(parse(read(&path)?.as_deref())? == original);
        Ok(())
    })
}

#[test]
fn zcode_legacy_receipt_with_a_hidden_provider_requires_reconnection() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let path = dir.path().join("provider_config.json");
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = support::fixture_menu();
    let model = menu.default_model.as_deref().ok_or(FAILED)?;
    let origin = "http://127.0.0.1:9";
    varyai_backend::services::agent_clients::with_test_config(&path, || {
        let mut legacy = manager.build("zcode", &menu, origin, model)?;
        let rules =
            &mut legacy.files[0].installed["config"]["providerConfigRules"]["providerRules"];
        rules[0]["enabled"] = json!(false);
        rules[0]["config"]["visibility"] = json!("hidden");
        manager.install(legacy)?;
        assert!(
            manager
                .status_with_desktop("zcode", |_, _| None)?
                .recovery_pending
        );
        manager
            .update("zcode", &menu, origin, Some(model))?
            .ok_or(FAILED)?;
        assert!(
            manager
                .status_with_desktop("zcode", |_, _| None)?
                .configured
        );
        manager.disconnect("zcode")?;
        assert!(!path.exists());
        Ok(())
    })
}

#[test]
fn zcode_switches_provider_files_only_on_explicit_reconnect() -> Result<(), String> {
    use varyai_backend::services::agent_clients::with_test_config;
    varyai_agents::ensure_installed();
    for copied in [false, true] {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let old = dir.path().join("previous.json");
        let active = dir.path().join("active.json");
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let menu = support::fixture_menu();
        let model = menu.default_model.as_deref().ok_or(FAILED)?;
        let origin = "http://127.0.0.1:9";
        let native = json!({"schemaVersion":1,"config":{
            "providerConfigRules":{"providerRules":[{"providerId":"account:zai-start-plan","config":{}}]},
            "modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}
        }});
        fs::write(&old, native.to_string()).map_err(|_| FAILED)?;
        with_test_config(&old, || {
            manager.install(manager.build("zcode", &menu, origin, model)?)
        })?;
        if copied {
            fs::copy(&old, &active).map_err(|_| FAILED)?;
        }
        with_test_config(&active, || -> Result<(), String> {
            let status = manager.status_with_desktop("zcode", |_, _| None)?;
            assert!(!status.configured && status.recovery_pending);
            let before = read(&active)?;
            assert!(manager.refresh("zcode", &menu, origin)?.is_none());
            assert!(read(&active)? == before);
            if copied {
                assert!(manager
                    .refresh_for_reapply("zcode", &menu, origin, model)?
                    .is_none());
                manager.release_for_reapply("zcode")?;
                manager.install(manager.build("zcode", &menu, origin, model)?)?;
            } else {
                manager
                    .update("zcode", &menu, origin, Some(model))?
                    .ok_or(FAILED)?;
            }
            assert!(parse(read(&old)?.as_deref())? == native);
            assert!(
                manager
                    .status_with_desktop("zcode", |_, _| None)?
                    .configured
            );
            let installed = parse(read(&active)?.as_deref())?;
            assert_eq!(
                installed["config"]["defaultModelSelection"]["providerId"],
                "varyai-shared-catalog"
            );
            manager.disconnect("zcode")?;
            if copied {
                assert!(parse(read(&active)?.as_deref())? == native);
            } else {
                assert!(!active.exists());
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn zcode_reconnect_preserves_version_metadata_and_native_rules() -> Result<(), String> {
    varyai_agents::ensure_installed();
    for version in [
        None,
        Some(json!(4)),
        Some(json!("future")),
        Some(Value::Null),
    ] {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("provider_config.json");
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let menu = support::fixture_menu();
        let model = menu.default_model.as_deref().ok_or(FAILED)?;
        let origin = "http://127.0.0.1:9";
        let mut native = json!({"config":{
            "providerConfigRules":{"providerRules":[{"providerId":"native"}]},
            "modelConfigRules":{"providerModelRules":[{"providerId":"native","modelId":"keep"}]}
        }});
        if let Some(v) = &version {
            native["schemaVersion"] = v.clone();
        }
        fs::write(&path, native.to_string()).map_err(|_| FAILED)?;
        varyai_backend::services::agent_clients::with_test_config(
            &path,
            || -> Result<(), String> {
                manager.install(manager.build("zcode", &menu, origin, model)?)?;
                manager.suspend("zcode")?;
                assert_eq!(parse(read(&path)?.as_deref())?, native);
                manager
                    .update("zcode", &menu, origin, Some(model))?
                    .ok_or(FAILED)?;
                let live = parse(read(&path)?.as_deref())?;
                assert_eq!(live.get("schemaVersion"), version.as_ref());
                for pointer in [
                    "/config/providerConfigRules/providerRules",
                    "/config/modelConfigRules/providerModelRules",
                ] {
                    let rules = live
                        .pointer(pointer)
                        .and_then(Value::as_array)
                        .ok_or(FAILED)?;
                    assert!(rules.contains(&native.pointer(pointer).ok_or(FAILED)?[0]));
                    assert!(rules
                        .iter()
                        .any(|rule| rule["providerId"] == "varyai-shared-catalog"));
                }
                manager.disconnect("zcode")?;
                assert_eq!(parse(read(&path)?.as_deref())?, native);
                Ok(())
            },
        )?;
    }
    Ok(())
}

#[test]
fn suspended_receipts_reconnect_after_a_restored_field_is_edited() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let path = dir.path().join("config.toml");
    fs::write(
        &path,
        "default_model = \"native/one\"\n\n[providers.native]\ntype = \"kimi\"\napi_key = \"synthetic-native\"\n\n[models.\"native/one\"]\nprovider = \"native\"\nmodel = \"one\"\nmax_context_size = 128000\n",
    )
    .map_err(|_| FAILED)?;
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = support::fixture_menu();
    let selected = menu.default_model.clone().ok_or(FAILED)?;
    let origin = "http://127.0.0.1:9";
    let receipt = varyai_backend::services::agent_clients::with_test_config(&path, || {
        manager.build("kimi", &menu, origin, &selected)
    })?;
    manager.install(receipt)?;
    manager.suspend("kimi")?;
    assert!(manager
        .load("kimi")?
        .is_some_and(|receipt| receipt.suspended));
    // Kimi Code rewrites default_model when the user picks another model
    // while the shared projection is suspended.
    fs::write(
        &path,
        "default_model = \"native/two\"\n\n[providers.native]\ntype = \"kimi\"\napi_key = \"synthetic-native\"\n\n[models.\"native/one\"]\nprovider = \"native\"\nmodel = \"one\"\nmax_context_size = 128000\n",
    )
    .map_err(|_| FAILED)?;
    varyai_backend::services::agent_clients::with_test_config(&path, || {
        manager.update("kimi", &menu, origin, Some(&selected))
    })?
    .ok_or(FAILED)?;
    assert!(manager.status("kimi")?.configured);
    let live = Format::Toml.parse(read(&path)?.as_deref())?;
    assert_eq!(live["default_model"], json!("Fixture"));
    assert_eq!(
        live["providers"]["native"]["api_key"],
        json!("synthetic-native")
    );
    assert!(live["providers"].get("Vary AI").is_some());
    Ok(())
}
#[test]
fn original_absence_and_unrelated_siblings_survive_disconnect() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let path = dir.path().join("client.json");
    let file = FileEdit::prepare(path.clone(), |v| {
        v["env"] = json!({"LOCAL":"synthetic"});
        Ok(())
    })?;
    file.write()?;
    let mut value = parse(read(&path)?.as_deref())?;
    value["theme"] = json!("dark");
    fs::write(&path, value.to_string()).map_err(|_| FAILED)?;
    file.restore()?;
    assert_eq!(parse(read(&path)?.as_deref())?, json!({"theme":"dark"}));
    Ok(())
}
#[test]
fn update_rebuilds_when_managed_file_count_changes() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let path = dir.path().join("kimi.toml");
    let extra_path = dir.path().join("extra.json");
    fs::write(&extra_path, "{}").map_err(|_| FAILED)?;
    let manager = Manager {
        root: dir.path().join("connections"),
    };
    let menu = support::fixture_menu();
    let selected = menu.default_model.clone().ok_or(FAILED)?;
    let origin = "http://127.0.0.1:9";
    let mut receipt = varyai_backend::services::agent_clients::with_test_config(&path, || {
        manager.build("kimi", &menu, origin, &selected)
    })?;
    let extra_edit = FileEdit::prepare(extra_path.clone(), |v| {
        v["legacy"] = json!(true);
        Ok(())
    })?;
    receipt.files.push(extra_edit);
    manager.install(receipt)?;
    let updated = varyai_backend::services::agent_clients::with_test_config(&path, || {
        manager.update("kimi", &menu, origin, Some(&selected))
    })?
    .ok_or(FAILED)?;
    assert_eq!(updated.files.len(), 1);
    assert_eq!(parse(read(&extra_path)?.as_deref())?, json!({}));
    Ok(())
}

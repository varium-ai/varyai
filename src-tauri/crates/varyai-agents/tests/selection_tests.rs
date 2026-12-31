#![allow(dead_code, unused_imports)]
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::selection::{adopt, paths, preserve};
use varyai_backend::services::agent_connections::{
    at, put, read, FileEdit, Manager, Receipt, FAILED,
};

#[test]
fn changed_native_selection_wins_over_an_unchanged_secondary_file() -> Result<(), String> {
    varyai_agents::ensure_installed();
    for changed in 0..2 {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let env = FileEdit::prepare_format(
            dir.path().join("env"),
            varyai_backend::services::agent_connections::Format::Env,
            |value| {
                value["GEMINI_MODEL"] = json!("Model A");
                Ok(())
            },
        )?;
        let settings = FileEdit::prepare(dir.path().join("settings.json"), |value| {
            value["model"]["name"] = json!("Model A");
            Ok(())
        })?;
        let receipt = Receipt {
            app: "gemini".into(),
            token: "synthetic-only".into(),
            model: "vary-provider/a".into(),
            model_map: BTreeMap::from([
                ("Model A".into(), "vary-provider/a".into()),
                ("Model B".into(), "vary-provider/b".into()),
            ]),
            visible_models: None,
            files: vec![env, settings],
            suspended: false,
            applied_at_ms: None,
        };
        manager.install(receipt.clone())?;
        let file = &receipt.files[changed];
        let mut value = file.installed.clone();
        if changed == 0 {
            value["GEMINI_MODEL"] = json!("Model B");
        } else {
            value["model"]["name"] = json!("Model B");
        }
        fs::write(&file.path, file.format.encode(None, &value)?).map_err(|_| FAILED)?;
        assert_eq!(
            manager.status("gemini")?.model.as_deref(),
            Some("vary-provider/b")
        );
    }
    Ok(())
}

#[test]
fn claude_readable_upgrade_preserves_selected_model_and_context_suffix() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let alias = "vary-provider/model-b";
    let name = "Model B · Supplier · VaryAI";
    for (wire, expected) in [
        (alias.to_owned(), name.to_owned()),
        (format!("{alias}[1m]"), format!("{name}[1m]")),
        ("native-choice".into(), "native-choice".into()),
    ] {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let file = FileEdit::prepare(dir.path().join("settings.json"), |value| {
            value["model"] = json!(wire);
            Ok(())
        })?;
        let old = Receipt {
            app: "claude".into(),
            token: "synthetic-token".into(),
            model: "vary-provider/model-a".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: None,
        };
        let mut next = old.clone();
        next.model_map.insert(name.into(), alias.into());
        next.files[0].installed =
            json!({"model":"Model A", "modelPicker":{"options":[{"model":name}]}});
        preserve(&old, &mut next)?;
        assert_eq!(next.files[0].installed["model"], expected);
    }
    Ok(())
}

#[test]
fn routing_group_regression_grok_adopts_managed_profile_instead_of_its_stale_wire_name(
) -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let path = dir.path().join("config.toml");
    let profile = "中文路由组 · routing group";
    let wire = "Previous group name";
    let alias = "vary-auto/fixture";
    let token = "synthetic-token";
    let file = FileEdit::prepare_format(
        path.clone(),
        varyai_backend::services::agent_connections::Format::Toml,
        |config| {
            *config = json!({
                "models":{"default":"Native"},
                "model":{
                    "Native":{"model":"grok-native"},
                    profile:{"model":wire,"api_key":token}
                }
            });
            Ok(())
        },
    )?;
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    manager.install(Receipt {
        app: "grokbuild".into(),
        token: token.into(),
        model: "vary-provider/previous".into(),
        model_map: BTreeMap::from([(wire.into(), alias.into())]),
        visible_models: None,
        files: vec![file],
        suspended: false,
        applied_at_ms: None,
    })?;
    FileEdit::prepare_format(
        path,
        varyai_backend::services::agent_connections::Format::Toml,
        |config| {
            config["models"]["default"] = json!(profile);
            Ok(())
        },
    )?
    .write()?;
    let status = manager.status("grokbuild")?;
    assert!(status.enabled);
    assert_eq!(status.model.as_deref(), Some(alias));
    let receipt = manager.load("grokbuild")?.ok_or(FAILED)?;
    assert_eq!(receipt.files[0].installed["models"]["default"], profile);
    let original = receipt.files[0]
        .format
        .parse(receipt.files[0].original.as_deref())?;
    assert_ne!(original["models"]["default"], profile);
    let next_profile = "Renamed group · routing group";
    let mut next = receipt.clone();
    next.files[0].installed["models"]["default"] = json!(next_profile);
    preserve(&receipt, &mut next)?;
    assert_eq!(next.files[0].installed["models"]["default"], next_profile);
    Ok(())
}

#[test]
fn readable_catalog_upgrade_preserves_native_selection_and_pi_scope() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let alias = "vary-provider/model-b";
    let name = "Model B · Supplier · VaryAI";
    for app in ["pi", "hermes", "grokbuild"] {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("config");
        let choice_path = paths(app)
            .last()
            .ok_or(FAILED)?
            .iter()
            .map(|key| (*key).into())
            .collect::<Vec<String>>();
        let wire = if app == "grokbuild" {
            "vary-old-hash"
        } else {
            alias
        };
        let file = FileEdit::prepare(path, |value| {
            put(value, &choice_path, Some(json!(wire)))?;
            value["model"][wire] = json!({"model":alias});
            value["enabledModels"] = json!(["native/model", format!("varyai/{alias}")]);
            Ok(())
        })?;
        let old = Receipt {
            app: app.into(),
            token: "synthetic-token".into(),
            model: "vary-provider/model-a".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: None,
        };
        let mut next = old.clone();
        next.model_map.insert(name.into(), alias.into());
        next.files[0].installed["catalog"] = json!([name]);
        put(
            &mut next.files[0].installed,
            &choice_path,
            Some(json!("Model A")),
        )?;
        preserve(&old, &mut next)?;
        assert_eq!(
            at(&next.files[0].installed, &choice_path),
            Some(&json!(name)),
            "{app}"
        );
        if app == "pi" {
            assert_eq!(
                next.files[0].installed["enabledModels"],
                json!(["native/model", format!("varyai/{name}")])
            );
        }
    }
    Ok(())
}

#[test]
fn native_model_switches_keep_connections_active_without_reapply() -> Result<(), String> {
    use varyai_backend::services::agent_clients::with_test_config;
    varyai_agents::ensure_installed();
    for app in [
        "claude",
        "pi",
        "opencode",
        "gemini",
        "grokbuild",
        "openclaw",
        "hermes",
        "qoder",
        "kimi",
        "qwen",
        "zcode",
        "deepseek-harness",
    ] {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let path = dir.path().join("client.json");
        let choice_path = paths(app)
            .last()
            .ok_or(FAILED)?
            .iter()
            .map(|p| (*p).into())
            .collect::<Vec<String>>();
        let choice = if app == "zcode" {
            json!({"providerId":"varyai-shared-catalog","modelId":"Model B","options":{"reasoningLevel":"disabled"}})
        } else if app == "deepseek-harness" {
            json!([{"id":"agent-default-model","config":{"provider":"varyai-shared-catalog","model":"Model B"}}])
        } else {
            json!("Model B")
        };
        if ["kimi", "qwen"].contains(&app) {
            let mut baseline = json!({});
            put(&mut baseline, &choice_path, Some(json!("Model A")))?;
            fs::write(&path, baseline.to_string()).map_err(|_| FAILED)?;
        }
        let file = FileEdit::prepare(path.clone(), |v| {
            v["endpoint"] = json!("http://127.0.0.1:1/v1");
            v["token"] = json!("synthetic-only");
            v["catalog"] = json!(["Model A", "Model B"]);
            if app == "zcode" {
                v["config"] = json!({
                    "providerConfigRules":{"providerRules":[{
                        "providerId":"varyai-shared-catalog",
                        "config":{"personalModelIds":["Model A", "Model B"]}
                    }]},
                    "modelConfigRules":{"providerModelRules":[{
                        "providerId":"varyai-shared-catalog", "modelId":"Model B",
                        "config":{"enabled":true,"optionSpecs":{"reasoningLevel":{"values":["disabled"]}}}
                    }],"manualProviderModelRules":[]}
                });
            }
            put(v, &choice_path, Some(json!("Model A")))
        })?;
        manager.install(Receipt {
            app: app.into(),
            token: "synthetic-only".into(),
            model: "Model A".into(),
            model_map: BTreeMap::from([
                ("Model A".into(), "vary-provider/a".into()),
                ("Model B".into(), "vary-provider/b".into()),
            ]),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: None,
        })?;
        let mut live: Value = serde_json::from_str(&fs::read_to_string(&path).map_err(|_| FAILED)?)
            .map_err(|_| FAILED)?;
        put(&mut live, &choice_path, Some(choice.clone()))?;
        fs::write(&path, live.to_string()).map_err(|_| FAILED)?;
        let status = || with_test_config(&path, || manager.status(app));
        assert!(
            status()?.configured,
            "{app} model selection is not an ownership conflict"
        );
        assert_eq!(
            status()?.model.as_deref(),
            Some("vary-provider/b"),
            "{app} adopted model status"
        );
        let old = manager.load(app)?.ok_or(FAILED)?;
        assert_eq!(at(&old.files[0].installed, &choice_path), Some(&choice));
        let mut next = old.clone();
        put(
            &mut next.files[0].installed,
            &choice_path,
            Some(json!("Model A")),
        )?;
        preserve(&old, &mut next)?;
        assert_eq!(at(&next.files[0].installed, &choice_path), Some(&choice));
        live["token"] = json!("synthetic-external-change");
        fs::write(&path, live.to_string()).map_err(|_| FAILED)?;
        assert!(status()?.recovery_pending);
        assert!(
            !status()?.enabled,
            "external ownership must turn the switch off"
        );
        assert_eq!(
            fs::read_to_string(&path).map_err(|_| FAILED)?,
            live.to_string()
        );
        assert_eq!(with_test_config(&path, || manager.disconnect(app)), Ok(()));
        assert!(manager.load(app)?.is_none());
        let after: Value =
            json5::from_str(&fs::read_to_string(&path).map_err(|_| FAILED)?).map_err(|_| FAILED)?;
        assert_eq!(after["token"], json!("synthetic-external-change"));
    }
    Ok(())
}

#[test]
fn qwen_v1_adopts_preserves_and_upgrades_varyai_prefixed_model_selection() -> Result<(), String> {
    varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let path = dir.path().join("settings.json");
    let file = FileEdit::prepare(path.clone(), |v| {
        v["providers"]["varyai"] = json!({
            "type": "openai-compatible",
            "protocol": "openai",
            "authType": "bearer",
            "displayName": "Vary AI",
            "baseUrl": "http://127.0.0.1:15722/connections/qwen/v1",
            "apiKey": "synthetic-only",
            "model": "Model A",
            "models": [{"model": "Model A"}, {"model": "Model B"}]
        });
        v["model"]["name"] = json!("varyai/Model A");
        v["security"]["auth"]["selectedType"] = json!("openai");
        Ok(())
    })?;
    manager.install(Receipt {
        app: "qwen".into(),
        token: "synthetic-only".into(),
        model: "vary-provider/a".into(),
        model_map: BTreeMap::from([
            ("Model A".into(), "vary-provider/a".into()),
            ("Model B".into(), "vary-provider/b".into()),
        ]),
        visible_models: Some(vec!["Model A".into(), "Model B".into()]),
        files: vec![file],
        suspended: false,
        applied_at_ms: None,
    })?;

    // Simulate switching model inside Qwen Code v1 (/model) to varyai/Model B.
    let mut live: Value = serde_json::from_str(&fs::read_to_string(&path).map_err(|_| FAILED)?)
        .map_err(|_| FAILED)?;
    live["model"]["name"] = json!("varyai/Model B");
    fs::write(&path, live.to_string()).map_err(|_| FAILED)?;

    assert!(manager.status("qwen")?.configured);
    assert_eq!(
        manager.status("qwen")?.model.as_deref(),
        Some("vary-provider/b")
    );
    let old_v1 = manager.load("qwen")?.ok_or(FAILED)?;
    assert_eq!(old_v1.files[0].installed["model"]["name"], "varyai/Model B");

    // Preserving into a fresh v1 projection keeps the varyai/ prefix and syncs provider default.
    let mut next_v1 = old_v1.clone();
    next_v1.files[0].installed["model"]["name"] = json!("varyai/Model A");
    next_v1.files[0].installed["providers"]["varyai"]["model"] = json!("Model A");
    preserve(&old_v1, &mut next_v1)?;
    assert_eq!(
        next_v1.files[0].installed["model"]["name"],
        "varyai/Model B"
    );
    assert_eq!(
        next_v1.files[0].installed["providers"]["varyai"]["model"],
        "Model B"
    );

    // Upgrading a legacy v0 receipt (unprefixed Model B) into a v1 projection adds varyai/.
    let mut old_v0 = old_v1.clone();
    old_v0.files[0].installed["model"]["name"] = json!("Model B");
    let mut upgraded_v1 = old_v1.clone();
    upgraded_v1.files[0].installed["model"]["name"] = json!("varyai/Model A");
    preserve(&old_v0, &mut upgraded_v1)?;
    assert_eq!(
        upgraded_v1.files[0].installed["model"]["name"],
        "varyai/Model B"
    );
    assert_eq!(
        upgraded_v1.files[0].installed["providers"]["varyai"]["model"],
        "Model B"
    );
    Ok(())
}

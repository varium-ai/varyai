//! Native model choices do not change ownership of gateway endpoints or credentials.
use super::{at, put, Receipt, FAILED};
use serde_json::Value;

pub(super) fn paths(app: &str) -> &'static [&'static [&'static str]] {
    if let Some(adapter) = crate::agent_plugin::global_registry()
        .and_then(|registry| registry.get_by_str(app))
        .and_then(|plugin| plugin.default_model())
    {
        return adapter.selection_paths();
    }
    match app {
        "claude" => &[&["env", "ANTHROPIC_MODEL"], &["model"]],
        "pi" => &[&["defaultProvider"], &["defaultModel"]],
        "opencode" => &[&["model"]],
        "gemini" => &[&["GEMINI_MODEL"], &["model", "name"]],
        "grokbuild" => &[&["models", "default"]],
        "openclaw" => &[
            &["agents", "defaults", "model"],
            &["agents", "defaults", "model", "primary"],
        ],
        "hermes" => &[&["model", "provider"], &["model", "default"]],
        "qoder" => &[&["providers", "varyai", "model"]],
        "kimi" => &[&["default_model"]],
        "qwen" => &[&["model", "name"]],
        "zcode" => &[&["config", "defaultModelSelection"]],
        "deepseek-harness" => &[&["selection"]],
        "t3code" => &[
            &["model"],
            &["defaultModelSelection", "instanceId"],
            &["defaultModelSelection", "model"],
        ],
        _ => &[],
    }
}

fn valid(value: &Value) -> bool {
    match value {
        Value::String(value) => {
            !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
        }
        Value::Object(value) => !value.is_empty() && value.values().all(valid),
        Value::Array(value) => value.len() == 1 && value.iter().all(valid),
        _ => false,
    }
}

fn managed(value: &Value, receipt: &Receipt) -> bool {
    match value {
        Value::String(value) => {
            receipt.model_map.contains_key(value)
                || value == "varyai"
                || [
                    "varyai-",
                    "varyai/",
                    "vary-provider/",
                    "vary-auto/",
                    "vary-",
                ]
                .iter()
                .any(|prefix| value.starts_with(prefix))
        }
        Value::Object(value) => value.values().any(|value| managed(value, receipt)),
        Value::Array(value) => value.iter().any(|value| managed(value, receipt)),
        _ => false,
    }
}

fn grok_profile_wire<'a>(
    receipt: &Receipt,
    file: &'a super::FileEdit,
    choice: &Value,
) -> Option<&'a str> {
    if receipt.app != "grokbuild" {
        return None;
    }
    let profile = file.installed.get("model")?.get(choice.as_str()?)?;
    (profile["api_key"].as_str() == Some(receipt.token.as_str()))
        .then(|| profile["model"].as_str())
        .flatten()
}

pub(super) fn adopt(receipt: &mut Receipt) -> Result<(), String> {
    if receipt.suspended || paths(&receipt.app).is_empty() {
        return Ok(());
    }
    let mut selected = None;
    let mut selection_changed = false;
    for index in 0..receipt.files.len() {
        let file = &receipt.files[index];
        let live = file.format.parse(super::read(&file.path)?.as_deref())?;
        let mut baseline = file.format.parse(file.original.as_deref())?;
        let mut installed = file.installed.clone();
        let mut changed = false;
        for path in paths(&receipt.app) {
            let path = path
                .iter()
                .map(|key| (*key).into())
                .collect::<Vec<String>>();
            if receipt.app == "openclaw"
                && path.len() == 3
                && at(&installed, &path).is_some_and(Value::is_object)
            {
                continue;
            }
            if at(&file.installed, &path).is_none() {
                continue;
            }
            let Some(choice) = at(&live, &path).filter(|choice| valid(choice)) else {
                continue;
            };
            let grok_wire = grok_profile_wire(receipt, file, choice);
            let wire = grok_wire.or_else(|| {
                choice
                    .as_str()
                    .or_else(|| choice.get("modelId").and_then(Value::as_str))
                    .or_else(|| choice.pointer("/0/config/model").and_then(Value::as_str))
            });
            if let Some(wire) = wire {
                let wire = wire.strip_prefix("varyai/").unwrap_or(wire);
                let wire = if receipt.app == "claude" {
                    crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(wire)
                } else {
                    wire
                };
                let alias = receipt
                    .model_map
                    .get(wire)
                    .or_else(|| {
                        receipt
                            .model_map
                            .values()
                            .find(|alias| alias.as_str() == wire)
                    })
                    .cloned()
                    .or_else(|| {
                        ["vary-provider/", "vary-auto/", "auto/"]
                            .iter()
                            .any(|prefix| wire.starts_with(prefix))
                            .then(|| wire.to_owned())
                    });
                if let Some(alias) = alias {
                    let changed = at(&installed, &path) != Some(choice);
                    if selected.is_none() || (changed && !selection_changed) {
                        selected = Some(alias);
                        selection_changed = changed;
                    }
                }
            }
            if at(&installed, &path) == Some(choice) {
                continue;
            }
            put(&mut installed, &path, Some(choice.clone()))?;
            if grok_wire.is_none() && !managed(choice, receipt) {
                put(&mut baseline, &path, Some(choice.clone()))?;
                changed = true;
            }
        }
        let original = if changed {
            Some(file.format.encode(file.original.as_deref(), &baseline)?)
        } else {
            file.original.clone()
        };
        receipt.files[index].installed = installed;
        receipt.files[index].original = original;
    }
    if let Some(selected) = selected {
        receipt.model = selected;
    }
    Ok(())
}

fn contains(value: &Value, needle: &str) -> bool {
    match value {
        Value::String(value) => value == needle,
        Value::Object(value) => {
            value.contains_key(needle) || value.values().any(|v| contains(v, needle))
        }
        Value::Array(value) => value.iter().any(|v| contains(v, needle)),
        _ => false,
    }
}

fn renamed_model(
    old: &Receipt,
    names: &std::collections::BTreeMap<String, String>,
    visible: Option<&[String]>,
    file: &super::FileEdit,
    wire: &str,
) -> Option<String> {
    let base = if old.app == "claude" {
        crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(wire)
    } else {
        wire
    };
    let alias = old
        .model_map
        .get(base)
        .map(String::as_str)
        .or_else(|| {
            (old.app == "grokbuild")
                .then(|| {
                    file.installed
                        .get("model")?
                        .get(wire)?
                        .get("model")?
                        .as_str()
                })
                .flatten()
        })
        .unwrap_or(base);
    names.values().any(|id| id == alias).then(|| {
        let name = super::model_wire(names, visible, alias);
        format!("{name}{}", &wire[base.len()..])
    })
}

fn renamed_choice(
    old: &Receipt,
    names: &std::collections::BTreeMap<String, String>,
    visible: Option<&[String]>,
    file: &super::FileEdit,
    choice: &Value,
) -> Option<Value> {
    match choice {
        Value::String(wire) => {
            let prefixed = matches!(old.app.as_str(), "opencode" | "openclaw" | "qwen")
                && wire.starts_with("varyai/");
            let model = if prefixed {
                &wire["varyai/".len()..]
            } else {
                wire
            };
            renamed_model(old, names, visible, file, model).map(|name| {
                Value::String(if prefixed {
                    format!("varyai/{name}")
                } else {
                    name
                })
            })
        }
        Value::Object(value) => {
            let field = match old.app.as_str() {
                "zcode" => "modelId",
                "deepseek-harness" => "model",
                _ => return None,
            };
            let model = value.get(field)?.as_str()?;
            let name = renamed_model(old, names, visible, file, model)?;
            let mut choice = choice.clone();
            choice[field] = Value::String(name);
            Some(choice)
        }
        Value::Array(values) if old.app == "deepseek-harness" => {
            let mut choice = choice.clone();
            let name = renamed_choice(old, names, visible, file, values.first()?.get("config")?)?;
            choice[0]["config"] = name;
            Some(choice)
        }
        _ => None,
    }
}

pub(super) fn preserve(old: &Receipt, next: &mut Receipt) -> Result<(), String> {
    if paths(&old.app).is_empty() {
        return Ok(());
    }
    let catalogs = next
        .files
        .iter()
        .map(|file| file.installed.clone())
        .collect::<Vec<_>>();
    let names = &next.model_map;
    let visible = next.visible_models.as_deref();
    for file in &mut next.files {
        if old.app == "deepseek-harness" && matches!(file.format, super::Format::HarnessCredentials)
        {
            continue;
        }
        let prior = old
            .files
            .iter()
            .find(|prior| prior.path == file.path)
            .ok_or(FAILED)?;
        if old.app == "pi" {
            if let Some(models) = file
                .installed
                .get_mut("enabledModels")
                .and_then(Value::as_array_mut)
            {
                for model in models {
                    if let Some(name) = model
                        .as_str()
                        .and_then(|wire| wire.strip_prefix("varyai/"))
                        .and_then(|wire| renamed_model(old, names, visible, prior, wire))
                    {
                        *model = Value::String(format!("varyai/{name}"));
                    }
                }
            }
        }
        for path in paths(&old.app) {
            let path = path
                .iter()
                .map(|key| (*key).into())
                .collect::<Vec<String>>();
            let Some(choice) = at(&prior.installed, &path).filter(|choice| valid(choice)) else {
                continue;
            };
            // The fresh Grok configuration selects the profile for the adopted
            // canonical model. The old profile key and wire ID can both differ.
            if grok_profile_wire(old, prior, choice).is_some() {
                continue;
            }
            if old.app == "openclaw" && path.len() == 3 && choice.is_object() {
                continue;
            }
            if old.app == "claude"
                && path.first().is_some_and(|key| key == "env")
                && at(&file.installed, &path).is_none()
            {
                continue;
            }
            let renamed = renamed_choice(old, names, visible, prior, choice);
            let choice = renamed.as_ref().unwrap_or(choice);
            if old.app == "hermes" && path == ["model", "provider"] && managed(choice, old) {
                continue;
            }
            if old.app == "deepseek-harness"
                && choice
                    .pointer("/0/config/provider")
                    .and_then(Value::as_str)
                    .is_some_and(|provider| {
                        matches!(
                            provider,
                            "varyai-shared-catalog"
                                | "varyai-shared-catalog-responses"
                                | "varyai-shared-catalog-anthropic"
                        )
                    })
            {
                if let Some(model) = choice.pointer("/0/config/model").and_then(Value::as_str) {
                    let route = file.installed["providers"]
                        .as_object()
                        .into_iter()
                        .flat_map(|entries| entries.values())
                        .flat_map(|entry| {
                            entry["config"]["providers"]
                                .as_object()
                                .into_iter()
                                .flat_map(|routes| routes.iter())
                        })
                        .find(|(_, route)| {
                            route["models"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|row| row["id"] == model)
                        })
                        .map(|(id, _)| id.clone());
                    if let Some(route) = route {
                        let mut routed = choice.clone();
                        routed[0]["config"]["provider"] = Value::String(route);
                        put(&mut file.installed, &path, Some(routed))?;
                        continue;
                    }
                }
            }
            // Retain native choices and surviving shared models. Deleted shared models
            // use the newly projected default instead of a dangling model reference.
            let model = choice
                .as_str()
                .or_else(|| choice.get("modelId").and_then(Value::as_str))
                .or_else(|| choice.pointer("/0/config/model").and_then(Value::as_str))
                .map(|model| {
                    if old.app == "claude" {
                        crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(model)
                    } else {
                        model
                    }
                });
            if !managed(choice, old)
                || model.is_some_and(|model| {
                    visible.is_some_and(|visible| {
                        visible.iter().any(|wire| {
                            wire == model || wire == model.strip_prefix("varyai/").unwrap_or(model)
                        })
                    }) || catalogs.iter().any(|catalog| {
                        contains(catalog, model)
                            || contains(catalog, model.strip_prefix("varyai/").unwrap_or(model))
                    })
                })
            {
                if old.app == "zcode" && choice["providerId"] == "varyai-shared-catalog" {
                    let projected = &file.installed["config"]["defaultModelSelection"];
                    let preferred = choice["options"]["reasoningLevel"]
                        .as_str()
                        .or_else(|| {
                            (projected["modelId"] == choice["modelId"])
                                .then(|| projected["options"]["reasoningLevel"].as_str())
                                .flatten()
                        })
                        .map(str::to_owned);
                    put(&mut file.installed, &path, Some(choice.clone()))?;
                    crate::services::agent_clients::complete_zcode_default_selection(
                        &mut file.installed,
                        preferred.as_deref(),
                    )
                    .map_err(|_| FAILED)?;
                } else if old.app == "qwen" && managed(choice, old) {
                    if let Some(wire) = choice.as_str() {
                        let is_v1 = file.installed.pointer("/providers/varyai").is_some();
                        let bare = wire.strip_prefix("varyai/").unwrap_or(wire);
                        let normalized = if is_v1 {
                            format!("varyai/{bare}")
                        } else {
                            bare.to_owned()
                        };
                        put(&mut file.installed, &path, Some(Value::String(normalized)))?;
                        if is_v1 {
                            if let Some(provider) = file
                                .installed
                                .pointer_mut("/providers/varyai")
                                .and_then(Value::as_object_mut)
                            {
                                provider.insert("model".into(), Value::String(bare.to_owned()));
                            }
                        }
                    } else {
                        put(&mut file.installed, &path, Some(choice.clone()))?;
                    }
                } else {
                    put(&mut file.installed, &path, Some(choice.clone()))?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;
    use crate::services::agent_connections::{FileEdit, Manager};
    use serde_json::json;
    use std::{collections::BTreeMap, fs};

    #[test]
    fn changed_native_selection_wins_over_an_unchanged_secondary_file() -> Result<(), String> {
        for changed in 0..2 {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let manager = Manager {
                root: dir.path().join("receipts"),
            };
            let env = FileEdit::prepare_format(
                dir.path().join("env"),
                super::super::Format::Env,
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
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("config.toml");
        let profile = "中文路由组 · routing group";
        let wire = "Previous group name";
        let alias = "vary-auto/fixture";
        let token = "synthetic-token";
        let file = FileEdit::prepare_format(path.clone(), super::super::Format::Toml, |config| {
            *config = json!({
                "models":{"default":"Native"},
                "model":{
                    "Native":{"model":"grok-native"},
                    profile:{"model":wire,"api_key":token}
                }
            });
            Ok(())
        })?;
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
        FileEdit::prepare_format(path, super::super::Format::Toml, |config| {
            config["models"]["default"] = json!(profile);
            Ok(())
        })?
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
                json!({"providerId":"varyai-shared-catalog","modelId":"Model B"})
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
            let mut live: Value =
                serde_json::from_str(&fs::read_to_string(&path).map_err(|_| FAILED)?)
                    .map_err(|_| FAILED)?;
            put(&mut live, &choice_path, Some(choice.clone()))?;
            fs::write(&path, live.to_string()).map_err(|_| FAILED)?;
            assert!(
                manager.status(app)?.configured,
                "{app} model selection is not an ownership conflict"
            );
            assert_eq!(
                manager.status(app)?.model.as_deref(),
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
            assert!(manager.status(app)?.recovery_pending);
            assert!(
                !manager.status(app)?.enabled,
                "external ownership must turn the switch off"
            );
            assert_eq!(
                fs::read_to_string(&path).map_err(|_| FAILED)?,
                live.to_string()
            );
            assert_eq!(manager.disconnect(app), Ok(()));
            assert!(manager.load(app)?.is_none());
            let after: Value = json5::from_str(&fs::read_to_string(&path).map_err(|_| FAILED)?)
                .map_err(|_| FAILED)?;
            assert_eq!(after["token"], json!("synthetic-external-change"));
        }
        Ok(())
    }

    #[test]
    fn qwen_v1_adopts_preserves_and_upgrades_varyai_prefixed_model_selection() -> Result<(), String>
    {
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
}

//! Native model choices do not change ownership of gateway endpoints or credentials.
use super::{at, put, Receipt, FAILED};
use serde_json::Value;

pub fn paths(app: &str) -> &'static [&'static [&'static str]] {
    crate::agent_plugin::global_registry()
        .and_then(|registry| registry.get_by_str(app))
        .and_then(|plugin| plugin.default_model())
        .map_or(&[], |adapter| adapter.selection_paths())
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

pub fn adopt(receipt: &mut Receipt) -> Result<(), String> {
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

pub fn preserve(old: &Receipt, next: &mut Receipt) -> Result<(), String> {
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

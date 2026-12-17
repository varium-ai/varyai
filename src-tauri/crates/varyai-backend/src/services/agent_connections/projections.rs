use super::{put, FileEdit, Format, Model, Receipt, FAILED};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
enum PickerIds {
    Retained,
    SourceQualified,
    CurrentLabels,
    PiLabels,
    Stable,
}

pub fn named_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::Retained)
}

pub fn current_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::CurrentLabels)
}

pub fn pi_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::PiLabels)
}

pub fn stable_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::Stable)
}

pub fn source_qualified_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::SourceQualified)
}

fn catalog_names(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
    picker_ids: PickerIds,
) -> (Vec<Model>, String) {
    let mut projected = catalog.to_vec();
    let mut chosen = selected.to_owned();
    let reserved = catalog
        .iter()
        .map(|model| model.id.clone())
        .collect::<BTreeSet<_>>();
    let labels = catalog
        .iter()
        .map(|model| &model.name)
        .collect::<BTreeSet<_>>();
    let reserved_labels = labels
        .iter()
        .map(|label| label.to_lowercase())
        .collect::<BTreeSet<_>>();
    let mut label_counts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for model in &projected {
        *label_counts.entry(model.name.to_lowercase()).or_default() += 1;
    }
    let mut displayed = BTreeSet::new();
    let mut order = (0..projected.len()).collect::<Vec<_>>();
    order.sort_by(|a, b| catalog[*a].id.cmp(&catalog[*b].id));
    for index in order {
        let model = &mut projected[index];
        let internal = model.id.clone();
        if matches!(picker_ids, PickerIds::Stable) {
            model_map.insert(internal.clone(), internal);
        } else {
            let previous = super::model_wire(model_map, None, &internal);
            // Label edits keep an existing ID that already identifies its source.
            let has_source = previous
                .to_lowercase()
                .contains(&format!(" · {}", model.group.to_lowercase()));
            let base = if previous == internal
                || matches!(picker_ids, PickerIds::CurrentLabels | PickerIds::PiLabels)
                || (matches!(picker_ids, PickerIds::SourceQualified) && !has_source)
            {
                &model.name
            } else {
                previous
            }
            .to_owned();
            let mut name = base.clone();
            let mut duplicate = 2;
            while model_map.get(&name).is_some_and(|alias| {
                alias != &internal
                    && (reserved.contains(alias) || !matches!(picker_ids, PickerIds::CurrentLabels))
            }) || (reserved.contains(&name) && name != internal)
                || (name != base && labels.contains(&name))
            {
                name = format!("{base} ({duplicate})");
                duplicate += 1;
            }
            if internal == selected {
                chosen = name.clone();
            }
            model_map.insert(name.clone(), internal);
            model.id = name;
            // Pi prints both fields when they differ. Historical IDs stay in the
            // routing map, never as picker rows or IDs reusable by another supplier.
            if matches!(picker_ids, PickerIds::PiLabels) {
                model.name.clone_from(&model.id);
                continue;
            }
        }
        let label = model.name.clone();
        let is_duplicate_label = label_counts
            .get(&label.to_lowercase())
            .is_some_and(|&count| count > 1);
        let mut display = if is_duplicate_label {
            if let Some(native) = model.native_model.as_deref() {
                let candidate =
                    if let Some(prefix) = label.strip_suffix(&format!(" · {}", model.group)) {
                        format!("{prefix} ({native}) · {}", model.group)
                    } else {
                        format!("{label} ({native})")
                    };
                if !displayed.contains(&candidate.to_lowercase())
                    && !reserved_labels.contains(&candidate.to_lowercase())
                {
                    candidate
                } else {
                    label.clone()
                }
            } else {
                label.clone()
            }
        } else {
            label.clone()
        };
        let mut duplicate = 2;
        while displayed.contains(&display.to_lowercase())
            || (display != label && reserved_labels.contains(&display.to_lowercase()))
        {
            display = format!("{label} ({duplicate})");
            duplicate += 1;
        }
        displayed.insert(display.to_lowercase());
        model.name = display;
    }
    (projected, chosen)
}

fn gemini_label(label: &str) -> String {
    let label = label.trim();
    if label.is_empty()
        || label.contains(['?', '&', '#', '%', '\\', '$'])
        || label.contains("..")
        || label.chars().any(char::is_control)
        || label.split('/').any(|part| part == ".")
        || label.starts_with("models/")
        || label.starts_with("tunedModels/")
    {
        return crate::services::intent_routing::client::aliases::wire_name(
            &deunicode::deunicode(label).replace(['/', '.'], "-"),
        );
    }
    label.to_owned()
}

fn gemini_custom_headers(existing: &str) -> String {
    static USER_AGENT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)(^|,)[ \t]*user-agent[ \t]*:")
            .expect("valid User-Agent header pattern")
    });
    const LOCAL_AGENT: &str = "User-Agent: GeminiCLI-VaryAI";
    let existing = existing.trim();
    if USER_AGENT.is_match(existing) {
        USER_AGENT
            .replace_all(existing, "${1}User-Agent:")
            .into_owned()
    } else if existing.is_empty() {
        LOCAL_AGENT.to_owned()
    } else {
        format!("{existing}, {LOCAL_AGENT}")
    }
}

pub fn build(
    app: &str,
    catalog: &[Model],
    base: &str,
    token: &str,
    selected: &str,
    receipt: &mut Receipt,
    previous: Option<&Receipt>,
) -> Result<(), String> {
    let path = match app {
        "gemini" => crate::gemini_config::get_gemini_env_path(),
        "grokbuild" => crate::grok_config::get_grok_config_path(),
        "hermes" => crate::hermes_config::get_hermes_config_path(),
        "openclaw" => crate::openclaw_config::get_openclaw_config_path(),
        "qoder" => crate::qoder_config::path(),
        "kimi" | "qwen" | "zcode" | "deepseek-harness" => {
            crate::services::agent_clients::config_path(app).map_err(|_| FAILED)?
        }
        _ => return Err(FAILED.into()),
    };
    let (mut projected, chosen) = if app == "gemini" {
        for model in catalog {
            // Keep the former URL aliases addressable by existing sessions.
            receipt
                .model_map
                .insert(wire_id(&model.id), model.id.clone());
        }
        let mut labels = catalog.to_vec();
        for model in &mut labels {
            model.name = gemini_label(&model.name);
        }
        let (mut projected, chosen) = current_catalog(&labels, selected, &mut receipt.model_map);
        if receipt.model_map.len() > 16384 {
            return Err("intentRouting.limit".into());
        }
        for model in &mut projected {
            model.name.clone_from(&model.id);
        }
        (projected, chosen)
    } else if app == "deepseek-harness" {
        catalog_names(catalog, selected, &mut receipt.model_map, PickerIds::Stable)
    } else if matches!(app, "hermes" | "zcode") {
        // These clients list IDs without a separate display-name field. Keep
        // historical aliases routable while publishing source-qualified IDs.
        catalog_names(
            catalog,
            selected,
            &mut receipt.model_map,
            PickerIds::SourceQualified,
        )
    } else {
        named_catalog(catalog, selected, &mut receipt.model_map)
    };
    if app == "qoder" {
        // Keep established request aliases while refreshing native display labels.
        for (model, source) in projected.iter_mut().zip(catalog) {
            let suffix = format!(" · {}", source.group);
            model.name = if source.group.is_empty()
                || source.group == "routing"
                || source.name.ends_with(&suffix)
            {
                source.name.clone()
            } else {
                format!("{}{suffix}", source.name)
            };
        }
    }
    receipt.visible_models = Some(projected.iter().map(|model| model.id.clone()).collect());
    let credentials = if app == "deepseek-harness" {
        Some(super::harness_credentials::prepare(&path, token)?)
    } else {
        None
    };
    let mut file = edit(app, path, &projected, base, token, &chosen)?;
    if app == "deepseek-harness" {
        super::harness_credentials::protect_profile(&mut file)?;
    }
    receipt.files.push(file);
    if app == "hermes" {
        // Own each existing local profile separately so restore keeps foreign fields.
        for path in super::hermes::config_paths()?.into_iter().skip(1) {
            receipt
                .files
                .push(edit(app, path, &projected, base, token, &chosen)?);
        }
    }
    if let Some(credentials) = credentials {
        receipt.files.push(credentials);
    }
    if app == "gemini" {
        let settings = crate::gemini_config::get_gemini_settings_path();
        let prior = previous.and_then(|receipt| receipt.files.iter().find(|f| f.path == settings));
        receipt.files.push(FileEdit::prepare(settings, |value| {
            set(
                value,
                &["security", "auth", "selectedType"],
                json!("gemini-api-key"),
            )?;
            set(value, &["model", "name"], json!(chosen))?;
            set(value, &["experimental", "dynamicModelConfiguration"], json!(true))?;

            let definitions_path = ["modelConfigs".to_owned(), "modelDefinitions".to_owned()];
            if let Some(prior) = prior {
                let original = prior.format.parse(prior.original.as_deref())?;
                if let Some(definitions) = super::at(&prior.installed, &definitions_path).and_then(Value::as_object) {
                    for (id, definition) in definitions {
                        let mut path = definitions_path.to_vec();
                        path.push(id.clone());
                        let baseline = super::at(&original, &path);
                        if baseline != Some(definition)
                            && super::at(value, &path) == Some(definition)
                            && !projected.iter().any(|model| model.id == *id)
                        {
                            put(value, &path, baseline.cloned())?;
                        }
                    }
                }
            }
            for model in &projected {
                set(value, &["modelConfigs", "modelDefinitions", &model.id], json!({
                    "displayName":model.name, "isVisible":true, "tier":"custom", "family":"custom"
                }))?;
            }
            Ok(())
        })?);
    }
    Ok(())
}
pub fn wire_id(alias: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("vary-{:x}", Sha256::digest(alias.as_bytes()))
}
fn set(value: &mut Value, path: &[&str], next: Value) -> Result<(), String> {
    put(
        value,
        &path.iter().map(|p| p.to_string()).collect::<Vec<_>>(),
        Some(next),
    )
}
fn edit(
    app: &str,
    path: PathBuf,
    catalog: &[Model],
    base: &str,
    token: &str,
    selected: &str,
) -> Result<FileEdit, String> {
    let format = match app {
        "gemini" => Format::Env,
        "grokbuild" | "kimi" => Format::Toml,
        "hermes" => Format::Yaml,
        "deepseek-harness" => Format::Cordis,
        "qwen" => Format::Jsonc,
        "openclaw" => Format::Json5,
        _ => Format::Json,
    };
    FileEdit::prepare_format(path, format, |value| {
        match app {
            "gemini" => {
                for (key, next) in [
                    ("GOOGLE_GEMINI_BASE_URL", base.to_owned()),
                    ("GEMINI_API_KEY", token.to_owned()),
                    ("GEMINI_MODEL", selected.to_owned()),
                ] {
                    value[key] = json!(next);
                }
                // Gemini CLI includes the chosen model in User-Agent by default.
                // Keep that header byte-safe when an on-wire model ID contains Unicode.
                if catalog
                    .iter()
                    .any(|model| model.id.chars().any(|c| c > '\u{ff}'))
                {
                    let key = "GEMINI_CLI_CUSTOM_HEADERS";
                    value[key] = json!(gemini_custom_headers(
                        value[key].as_str().unwrap_or_default()
                    ));
                }
            }
            "grokbuild" => {
                let mut desired = serde_json::Map::new();
                for m in catalog {
                    let profile = m.name.clone();

                    let backend = match m.api {
                        "openai-responses" => "responses",
                        "anthropic-messages" => "messages",
                        _ => "chat_completions",
                    };
                    let mut row = json!({"model":m.id,"name":m.name,"base_url":format!("{base}/v1"),"api_key":token,"api_backend":backend});
                    if !m.reasoning_levels.is_empty() {
                        row["reasoning_efforts"] = json!(m.reasoning_levels);
                    }
                    if let Some(window) = super::working_window(m) {
                        row["context_window"] = json!(window);
                    }
                    desired.insert(profile, row);
                }
                let mut rows = value
                    .get("model")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                rows.retain(|_, row| row["api_key"].as_str() != Some(token));
                rows.extend(desired);
                value["model"] = json!(rows);
                let profile = catalog
                    .iter()
                    .find(|m| m.id == selected)
                    .map(|m| m.name.as_str())
                    .unwrap_or(selected);
                set(value, &["models", "default"], json!(profile))?;
                set(value, &["features", "campaigns"], json!(false))?;
            }
            "openclaw" => {
                let previous = value
                    .pointer("/models/providers/varyai/models")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|m| m["id"].as_str())
                    .map(|id| format!("varyai/{id}"))
                    .collect::<Vec<_>>();
                let rows = catalog.iter().map(|m| {
                    let mut row = json!({"id":m.id,"name":m.name,"input":if m.images {vec!["text","image"]} else {vec!["text"]}});
                    row["reasoning"] = json!(m.reasoning || m.reasoning_levels.iter().any(|level| level != "none"));
                    if let Some(w) = m.context_window { row["contextWindow"] = json!(w); }
                    row
                }).collect::<Vec<_>>();
                set(value, &["models", "mode"], json!("merge"))?;
                set(
                    value,
                    &["models", "providers", "varyai"],
                    json!({"baseUrl":format!("{base}/v1"),"apiKey":token,"api":"openai-completions","models":rows}),
                )?;
                let model_path = if value
                    .pointer("/agents/defaults/model")
                    .is_some_and(Value::is_string)
                {
                    vec!["agents", "defaults", "model"]
                } else {
                    vec!["agents", "defaults", "model", "primary"]
                };
                set(value, &model_path, json!(format!("varyai/{selected}")))?;
                if let Some(allow) = value.pointer_mut("/agents/defaults/modelPolicy/allow") {
                    let allow = allow.as_array_mut().ok_or(FAILED)?;
                    if !allow
                        .iter()
                        .any(|entry| matches!(entry.as_str(), Some("*") | Some("varyai/*")))
                    {
                        allow.push(json!("varyai/*"));
                    }
                }
                // Extend a native allowlist without hiding the user's own models.
                if value.pointer("/agents/defaults/models").is_some() {
                    let allowlist = value
                        .pointer_mut("/agents/defaults/models")
                        .and_then(Value::as_object_mut)
                        .ok_or(FAILED)?;
                    for alias in previous {
                        allowlist.remove(&alias);
                    }
                    for m in catalog {
                        set(
                            value,
                            &["agents", "defaults", "models", &format!("varyai/{}", m.id)],
                            json!({"alias":m.name}),
                        )?;
                    }
                }
            }
            "hermes" => {
                // Current Hermes reads named entries under providers, not custom_providers.
                if let Some(rows) = value.get_mut("custom_providers") {
                    let rows = rows.as_array_mut().ok_or(FAILED)?;
                    rows.retain(|row| row["name"] != "varyai");
                    if rows.is_empty() {
                        value
                            .as_object_mut()
                            .ok_or(FAILED)?
                            .remove("custom_providers");
                    }
                }
                let split = !value
                    .pointer("/providers/varyai/api_mode")
                    .is_some_and(|mode| mode != "chat_completions")
                    && catalog
                        .iter()
                        .any(|model| model.api == "anthropic-messages");
                for (id, mode) in [
                    ("varyai", "chat_completions"),
                    ("varyai-anthropic", "anthropic_messages"),
                ] {
                    if id == "varyai-anthropic" && !split {
                        if let Some(providers) =
                            value.get_mut("providers").and_then(Value::as_object_mut)
                        {
                            providers.remove(id);
                        }
                        continue;
                    }
                    let mut row = value
                        .get("providers")
                        .and_then(|providers| providers.get(id))
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    let mode = row["api_mode"]
                        .as_str()
                        .filter(|mode| {
                            matches!(
                                *mode,
                                "chat_completions" | "anthropic_messages" | "responses"
                            )
                        })
                        .unwrap_or(mode)
                        .to_owned();
                    row["name"] = json!(id);
                    row["base_url"] = json!(if mode == "anthropic_messages" {
                        base.to_owned()
                    } else {
                        format!("{base}/v1")
                    });
                    row["api_key"] = json!(token);
                    row["api_mode"] = json!(mode);
                    if row.get("extra_headers").is_none() {
                        row["extra_headers"] = json!({});
                    }
                    row["extra_headers"]["User-Agent"] = json!("hermes-agent");
                    row["session_affinity_header"] = json!("x-vary-hermes-session-id");
                    row["models"] = json!(catalog
                        .iter()
                        .filter(|model| !split
                            || (id == "varyai-anthropic") == (model.api == "anthropic-messages"))
                        .map(|model| model.id.clone())
                        .collect::<Vec<_>>());
                    set(value, &["providers", id], row)?;
                }
                let provider = if split
                    && catalog
                        .iter()
                        .any(|model| model.id == selected && model.api == "anthropic-messages")
                {
                    "varyai-anthropic"
                } else {
                    "varyai"
                };
                set(value, &["model", "default"], json!(selected))?;
                set(value, &["model", "provider"], json!(provider))?;
                // Hermes resolves the endpoint from the selected provider entry.
                super::put(value, &["model".into(), "base_url".into()], None)?;
            }
            "qoder" => {
                let mut config = client_config(catalog, base, token, selected);
                if let Some(rows) = config["models"].as_array_mut() {
                    for row in rows {
                        if let Some(model) = catalog.iter().find(|model| row["model"] == model.id) {
                            super::reasoning::qoder(row, model);
                        }
                    }
                }
                config["name"] = json!("Vary AI");
                config["model"] = json!(selected);
                config["type"] = json!("openai-compatible");
                config["authType"] = json!("bearer");
                crate::qoder_config::validate_provider(&config).map_err(|_| FAILED)?;
                set(value, &["providers", "varyai"], config)?;
            }
            "kimi" | "qwen" | "zcode" | "deepseek-harness" => {
                if app == "deepseek-harness" {
                    crate::services::deepseek_harness::project(
                        value, catalog, base, token, selected,
                    )?;
                    return Ok(());
                }
                let source = if app == "kimi" {
                    toml::to_string(value).map_err(|_| FAILED)?
                } else {
                    value.to_string()
                };
                let mut doc = crate::services::agent_clients::Document::parse(app, &source)
                    .map_err(|_| FAILED)?;
                let config = client_config(catalog, base, token, selected);
                doc.apply(app, "shared-catalog", "Vary AI", &config)
                    .map_err(|_| FAILED)?;
                *value = doc.value;
                for model in catalog {
                    if app == "kimi" {
                        super::reasoning::kimi(&mut value["models"][model.id.clone()], model);
                    } else if app == "qwen" {
                        if let Some(rows) = value
                            .pointer_mut("/providers/varyai/models")
                            .and_then(Value::as_array_mut)
                        {
                            for row in rows.iter_mut().filter(|row| row["model"] == model.id) {
                                super::reasoning::qoder(row, model);
                            }
                        }
                    } else if app == "zcode" {
                        for row in value
                            .pointer_mut("/config/modelConfigRules/providerModelRules")
                            .and_then(Value::as_array_mut)
                            .into_iter()
                            .flatten()
                            .filter(|row| {
                                row["providerId"] == "varyai-shared-catalog"
                                    && row["modelId"] == model.id
                            })
                        {
                            super::reasoning::zcode(&mut row["config"], model);
                        }
                    }
                }
                if app == "zcode" {
                    let preferred = catalog
                        .iter()
                        .find(|model| model.id == selected)
                        .and_then(|model| model.default_reasoning_level.as_deref());
                    crate::services::agent_clients::complete_zcode_default_selection(
                        value, preferred,
                    )
                    .map_err(|_| FAILED)?;
                }
                // Kimi requires a positive local ceiling even when upstream capacity
                // is unknown. Optional ZCode metadata can remain absent.
                for m in catalog.iter().filter(|m| m.context_window.is_none()) {
                    if app == "kimi" {
                        if let Some(row) = value["models"][m.id.clone()].as_object_mut() {
                            row.insert("max_context_size".into(), json!(128_000));
                        }
                    } else if app == "zcode" {
                        for row in value
                            .pointer_mut("/config/modelConfigRules/providerModelRules")
                            .and_then(Value::as_array_mut)
                            .into_iter()
                            .flatten()
                            .filter(|r| {
                                r["providerId"] == "varyai-shared-catalog" && r["modelId"] == m.id
                            })
                        {
                            if let Some(props) = row["config"]["properties"].as_object_mut() {
                                props.remove("contextWindow");
                            }
                        }
                    }
                }
            }
            _ => return Err(FAILED.into()),
        }
        Ok(())
    })
}
pub fn client_config(catalog: &[Model], base: &str, token: &str, selected: &str) -> Value {
    let mut rows = catalog
        .iter()
        .map(|m| {
            let mut row = json!({"model":m.id,"displayName":m.name});
            if let Some(w) = m.context_window {
                row["contextWindow"] = json!(w);
            }
            if let Some(tokens) = super::output_limit(m) {
                row["maxOutputTokens"] = json!(tokens);
            }
            row
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|m| m["model"].as_str() != Some(selected));
    json!({"baseUrl":format!("{base}/v1"),"apiKey":token,"protocol":"openai","models":rows})
}

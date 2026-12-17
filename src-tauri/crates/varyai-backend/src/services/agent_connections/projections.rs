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

pub(super) fn named_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::Retained)
}

pub(super) fn current_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::CurrentLabels)
}

pub(super) fn pi_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::PiLabels)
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

pub(super) fn build(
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
pub(super) fn client_config(catalog: &[Model], base: &str, token: &str, selected: &str) -> Value {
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

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;

    #[test]
    fn hermes_desktop_named_profiles_receive_the_same_provider_and_restore_independently(
    ) -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let profile = root.path().join("profiles/work");
        std::fs::create_dir_all(&profile).map_err(|_| FAILED)?;
        let original = "# synthetic profile\ntheme: light\nmodel: {default: native, provider: native}\nproviders: {native: {base_url: 'https://synthetic.invalid/v1'}}\n";
        std::fs::write(profile.join("config.yaml"), original).map_err(|_| FAILED)?;
        let catalog = vec![Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            icon: None,
            id: "auto/shared".into(),
            name: "Shared".into(),
            context_window: Some(100000),
            compact_at: None,
            group: "routing".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: true,
        }];
        for path in super::super::hermes::config_paths_in(root.path())? {
            let file = edit(
                "hermes",
                path.clone(),
                &catalog,
                "http://127.0.0.1:1/connections/synthetic",
                "synthetic-local",
                "auto/shared",
            )?;
            file.write()?;
            assert_eq!(
                file.installed["providers"]["varyai"]["session_affinity_header"],
                "x-vary-hermes-session-id"
            );
            assert_eq!(file.installed["model"]["provider"], "varyai");
            assert!(file.intact()?);
            file.restore()?;
            if path == profile.join("config.yaml") {
                assert_eq!(std::fs::read_to_string(path).map_err(|_| FAILED)?, original);
            }
        }
        Ok(())
    }

    #[test]
    fn qoder_display_labels_refresh_without_changing_existing_wire_aliases() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        crate::qoder_config::with_test_dir(root.path(), || {
            let model = Model {
                api: "openai-completions",
                native_model: None,
                output_tokens: None,
                cost: None,
                icon: None,
                id: "synthetic-route-a".into(),
                name: "Shared model".into(),
                context_window: None,
                compact_at: None,
                group: "Supplier A".into(),
                reasoning_levels: vec![],
                reasoning: false,
                default_reasoning_level: None,
                images: false,
            };
            let mut other = model.clone();
            other.id = "synthetic-route-b".into();
            other.group = "Supplier B".into();
            let mut group = model.clone();
            group.id = "synthetic-group".into();
            group.name = "My routing group".into();
            group.group = "routing".into();
            let mut catalog = vec![model, other, group];
            let mut receipt = Receipt {
                app: "qoder".into(),
                token: "synthetic-token".into(),
                model: catalog[0].id.clone(),
                model_map: Default::default(),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            };
            for renamed in [false, true] {
                if renamed {
                    catalog[0].name = "Renamed model".into();
                    catalog[0].group = "Renamed supplier".into();
                }
                let old_map = receipt.model_map.clone();
                receipt.files.clear();
                build(
                    "qoder",
                    &catalog,
                    "http://127.0.0.1:1",
                    "synthetic-token",
                    &catalog[0].id,
                    &mut receipt,
                    None,
                )?;
                let config = &receipt.files[0].installed["providers"]["varyai"];
                let rows = config["models"].as_array().ok_or(FAILED)?;
                for (model, label) in catalog.iter().zip([
                    if renamed {
                        "Renamed model · Renamed supplier"
                    } else {
                        "Shared model · Supplier A"
                    },
                    "Shared model · Supplier B",
                    "My routing group",
                ]) {
                    let wire = super::super::model_wire(
                        &receipt.model_map,
                        receipt.visible_models.as_deref(),
                        &model.id,
                    );
                    let row = rows.iter().find(|row| row["model"] == wire).ok_or(FAILED)?;
                    assert_eq!(row["displayName"], label);
                    assert_eq!(receipt.model_map.get(wire), Some(&model.id));
                }
                assert_eq!(config["model"], "Shared model");
                if renamed {
                    assert_eq!(receipt.model_map, old_map);
                }
                assert!(!crate::qoder_config::path().exists());
            }
            Ok(())
        })
    }

    #[test]
    fn harness_legacy_receipts_survive_unmarked_client_saves_and_disconnect() -> Result<(), String>
    {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = root.path().join("cordis.patch.yml");
        let source = "# Native profile\n- id: llm-pi-ai\n  config:\n    providers:\n      native:\n        baseURL: https://synthetic.invalid/v1\n        models: [{id: native-model}]\n- id: agent-default-model\n  config: {provider: native, model: native-model}\n";
        std::fs::write(&path, source).map_err(|_| FAILED)?;
        let mut doc = crate::services::deepseek_harness::parse(source)?;
        crate::services::deepseek_harness::apply(
            &mut doc,
            "shared-catalog",
            "Vary AI",
            &json!({"baseUrl":"http://127.0.0.1:1/v1","protocol":"openai","apiKey":"synthetic-only","models":[{"model":"shared-model"}]}),
        )?;
        let mut file = FileEdit::prepare_format(path.clone(), Format::Cordis, |value| {
            *value = doc.clone();
            Ok(())
        })?;
        let native: Value = serde_yaml::from_str(source).map_err(|_| FAILED)?;
        let mut legacy = doc.clone();
        legacy["patches"] = native.clone();
        file.installed = legacy;
        let mut rows = native.as_array().cloned().ok_or(FAILED)?;
        let mut route = rows[0].clone();
        route["name"] = json!("@deepseek-ai/dsh-llm-pi-ai");
        route["config"]["providers"]["varyai-shared-catalog"] = doc["providers"]
            ["varyai-provider-shared-catalog"]["config"]["providers"]["varyai-shared-catalog"]
            .clone();
        rows.push(route);
        rows.push(doc["selection"][0].clone());
        let unmarked = format!(
            "{}# END VaryAI model providers\n",
            serde_yaml::to_string(&rows).map_err(|_| FAILED)?
        );
        std::fs::write(&path, unmarked).map_err(|_| FAILED)?;
        let manager = super::super::Manager {
            root: root.path().join("receipts"),
        };
        std::fs::create_dir_all(&manager.root).map_err(|_| FAILED)?;
        let receipt = Receipt {
            app: "deepseek-harness".into(),
            token: "synthetic-only".into(),
            model: "shared-model".into(),
            model_map: Default::default(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: None,
        };
        std::fs::write(
            manager.root.join("deepseek-harness.json"),
            serde_json::to_vec(&receipt).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED)?;
        assert!(manager.status("deepseek-harness")?.configured);
        manager.disconnect("deepseek-harness")?;
        assert_eq!(std::fs::read_to_string(path).map_err(|_| FAILED)?, source);
        Ok(())
    }

    #[test]
    fn qwen_jsonc_provider_edits_retain_comments_and_context() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = root.path().join("settings.json");
        let source = "{\n // Native preference\n \"theme\":\"synthetic\",\n}\n";
        std::fs::write(&path, source).map_err(|_| FAILED)?;
        let config = json!({"baseUrl":"http://127.0.0.1:1/v1","protocol":"openai","apiKey":"synthetic-only","models":[{"model":"shared-model","contextWindow":128000}]});
        let mut doc =
            crate::services::agent_clients::Document::parse("qwen", source).map_err(|_| FAILED)?;
        doc.apply("qwen", "shared-catalog", "Vary AI", &config)
            .map_err(|_| FAILED)?;
        let encoded = doc.encode().map_err(|_| FAILED)?;
        assert!(encoded.contains("// Native preference"));
        assert_eq!(
            super::super::jsonc::parse(&encoded)?["modelProviders"]["openai"][0]
                ["generationConfig"]["contextWindowSize"],
            128000
        );
        Ok(())
    }

    #[test]
    fn qwen_v1_projects_providers_varyai_with_capabilities_and_restores_cleanly(
    ) -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = root.path().join("settings.json");
        let source = "{\n // Native preference\n \"theme\":\"synthetic\",\n}\n";
        std::fs::write(&path, source).map_err(|_| FAILED)?;
        let catalog = vec![Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: Some(32768),
            cost: None,
            icon: None,
            id: "Zai-org/GLM-5.3 · lyra111".into(),
            name: "Zai-org/GLM-5.3 · lyra111".into(),
            context_window: Some(200000),
            compact_at: None,
            group: "lyra111".into(),
            reasoning_levels: vec!["none".into(), "low".into(), "high".into()],
            reasoning: true,
            default_reasoning_level: Some("high".into()),
            images: true,
        }];
        let file = crate::services::agent_clients::with_test_qwen_version(
            Some("1.0.0-preview.2"),
            || {
                edit(
                    "qwen",
                    path.clone(),
                    &catalog,
                    "http://127.0.0.1:15722/connections/qwen",
                    "synthetic-token",
                    &catalog[0].id,
                )
            },
        )?;
        file.write()?;
        let written = std::fs::read_to_string(&path).map_err(|_| FAILED)?;
        assert!(written.contains("// Native preference"));
        let parsed = super::super::jsonc::parse(&written)?;
        assert!(parsed.get("modelProviders").is_none());
        assert!(parsed.get("env").is_none());
        assert!(parsed["model"].get("baseUrl").is_none());
        assert_eq!(parsed["model"]["name"], "varyai/Zai-org/GLM-5.3 · lyra111");
        assert_eq!(parsed["security"]["auth"]["selectedType"], "openai");
        let varyai = &parsed["providers"]["varyai"];
        crate::qoder_config::validate_provider(varyai).map_err(|_| FAILED)?;
        assert_eq!(varyai["type"], "openai-compatible");
        assert_eq!(varyai["protocol"], "openai");
        assert_eq!(varyai["authType"], "bearer");
        assert_eq!(varyai["displayName"], "Vary AI");
        assert_eq!(varyai["apiKey"], "synthetic-token");
        assert_eq!(
            varyai["baseUrl"],
            "http://127.0.0.1:15722/connections/qwen/v1"
        );
        assert_eq!(varyai["model"], "Zai-org/GLM-5.3 · lyra111");
        assert_eq!(varyai["models"][0]["contextWindow"], 200000);
        assert_eq!(varyai["models"][0]["maxOutputTokens"], 32768);
        assert_eq!(varyai["models"][0]["capabilities"]["tools"], true);
        assert_eq!(varyai["models"][0]["capabilities"]["vision"], true);
        assert_eq!(
            varyai["models"][0]["capabilities"]["thinking"]["supportedEffortLevels"],
            json!(["low", "high"])
        );
        file.restore()?;
        let restored =
            super::super::jsonc::parse(&std::fs::read_to_string(&path).map_err(|_| FAILED)?)?;
        assert_eq!(restored, json!({"theme": "synthetic"}));
        Ok(())
    }

    #[test]
    fn magpie_harness_protocol_routes_limits_and_native_provider_schema() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let catalog = [
            "openai-completions",
            "openai-responses",
            "anthropic-messages",
        ]
        .map(|api| Model {
            api,
            native_model: if api == "anthropic-messages" {
                Some("claude-opus-5-5".into())
            } else {
                None
            },
            output_tokens: Some(393216),
            cost: None,
            id: api.into(),
            name: api.into(),
            context_window: Some(500000),
            compact_at: None,
            group: "Synthetic".into(),
            reasoning_levels: vec!["none".into(), "high".into()],
            reasoning: true,
            default_reasoning_level: None,
            images: true,
            icon: None,
        });
        let path = root.path().join("cordis.patch.yml");
        let file = edit(
            "deepseek-harness",
            path.clone(),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            "anthropic-messages",
        )?;
        file.write()?;
        let doc = crate::services::deepseek_harness::parse(
            &std::fs::read_to_string(&path).map_err(|_| FAILED)?,
        )?;
        assert_eq!(
            crate::services::deepseek_harness::selection(&doc)["provider"],
            "varyai-shared-catalog-anthropic"
        );
        for (suffix, api) in [
            ("", "openai-completions"),
            ("-responses", "openai-responses"),
            ("-anthropic", "anthropic-messages"),
        ] {
            let profile = &doc["providers"][format!("varyai-provider-shared-catalog{suffix}")]
                ["config"]["providers"][format!("varyai-shared-catalog{suffix}")];
            assert_eq!(profile["api"], api);
            assert_eq!(
                profile["apiKeyEnv"],
                crate::services::deepseek_harness::GATEWAY_KEY_REF
            );
            assert!(profile["headers"].get("Authorization").is_none());
            assert_eq!(profile["streamIdleTimeoutMs"], 600000);
            assert_eq!(profile["models"][0]["maxTokens"], 184464);
            if api == "anthropic-messages" {
                assert_eq!(
                    profile["models"][0]["compat"]["forceAdaptiveThinking"],
                    true
                );
            }
            assert_eq!(
                profile["baseURL"],
                if api == "anthropic-messages" {
                    "http://127.0.0.1:1"
                } else {
                    "http://127.0.0.1:1/v1"
                }
            );
        }
        assert_eq!(
            super::super::pi_model(&catalog[2])["compat"]["forceAdaptiveThinking"],
            true
        );
        let mut saved = doc.clone();
        let profile = &mut saved["providers"]["varyai-provider-shared-catalog"]["config"]
            ["providers"]["varyai-shared-catalog"];
        profile["api"] = json!("openai-responses");
        profile["streamIdleTimeoutMs"] = json!(120000);
        profile["headers"]["User-Agent"] = json!("synthetic-client");
        profile["models"][0]["compat"] = json!({"supportsStore":false});
        let mut adopted = crate::services::deepseek_harness::adopt(&doc, &saved);
        assert_eq!(adopted, saved);
        crate::services::deepseek_harness::project(
            &mut adopted,
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            "anthropic-messages",
        )?;
        let profile = &adopted["providers"]["varyai-provider-shared-catalog"]["config"]
            ["providers"]["varyai-shared-catalog"];
        assert_eq!(profile["api"], "openai-responses");
        assert_eq!(profile["streamIdleTimeoutMs"], 120000);
        assert_eq!(profile["models"][0]["compat"]["supportsStore"], false);
        assert_eq!(profile["models"][0]["compat"]["supportsStrictMode"], true);
        for field in ["baseURL", "credential", "catalog"] {
            let mut changed = saved.clone();
            let profile = &mut changed["providers"]["varyai-provider-shared-catalog"]["config"]
                ["providers"]["varyai-shared-catalog"];
            match field {
                "baseURL" => profile["baseURL"] = json!("https://synthetic.invalid/v1"),
                "credential" => {
                    profile["headers"]["Authorization"] = json!("Bearer synthetic-foreign")
                }
                _ => profile["models"][0]["id"] = json!("synthetic-foreign-model"),
            }
            assert_ne!(
                crate::services::deepseek_harness::adopt(&doc, &changed),
                changed
            );
        }
        let hermes = edit(
            "hermes",
            root.path().join("hermes.yaml"),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            "anthropic-messages",
        )?;
        assert_eq!(
            hermes.installed["providers"]["varyai"]["api_mode"],
            "chat_completions"
        );
        assert_eq!(
            hermes.installed["providers"]["varyai-anthropic"]["api_mode"],
            "anthropic_messages"
        );
        assert_eq!(hermes.installed["model"]["provider"], "varyai-anthropic");
        for id in ["varyai", "varyai-anthropic"] {
            assert_eq!(
                hermes.installed["providers"][id]["session_affinity_header"],
                "x-vary-hermes-session-id"
            );
        }
        assert!(hermes.installed.get("custom_providers").is_none());
        let kimi = edit(
            "kimi",
            root.path().join("kimi.toml"),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            "openai-completions",
        )?;
        assert_eq!(kimi.installed["providers"]["Vary AI"]["type"], "kimi");
        let qwen = edit(
            "qwen",
            root.path().join("qwen.json"),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            "openai-completions",
        )?;
        assert_eq!(
            qwen.installed["modelProviders"]["openai"][0]["generationConfig"]["contextWindowSize"],
            500000
        );
        Ok(())
    }

    #[test]
    fn magpie_grok_native_protocol_and_campaign_contract() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = root.path().join("config.toml");
        let original = "[features]\ncampaigns = true\n[models]\ndefault = 'native'\n";
        std::fs::write(&path, original).map_err(|_| FAILED)?;
        let model = Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            id: "synthetic".into(),
            name: "Synthetic".into(),
            context_window: None,
            compact_at: None,
            group: "Synthetic".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: false,
            icon: None,
        };
        let file = edit(
            "grokbuild",
            path.clone(),
            &[model],
            "http://127.0.0.1:1",
            "synthetic-only",
            "synthetic",
        )?;
        assert_eq!(file.installed["features"]["campaigns"], false);
        assert_eq!(
            file.installed["model"]["Synthetic"]["api_backend"],
            "chat_completions"
        );
        file.write()?;
        file.restore()?;
        assert_eq!(std::fs::read_to_string(path).map_err(|_| FAILED)?, original);
        Ok(())
    }

    #[test]
    fn readable_names_are_stable_with_duplicates_reserved_names_and_legacy_maps() {
        let model = Model {
            api: "openai-completions",
            native_model: None,
            id: "vary-provider/a".into(),
            name: "Zeta".into(),
            output_tokens: None,
            cost: None,
            context_window: None,
            compact_at: None,
            group: "Synthetic".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: false,
            icon: None,
        };
        let mut duplicate = model.clone();
        duplicate.id = "vary-provider/b".into();
        let mut reserved = model.clone();
        reserved.id = "vary-provider/c".into();
        reserved.name = "Zeta (2)".into();
        let mut maps = Vec::new();
        for catalog in [
            vec![model.clone(), duplicate.clone(), reserved.clone()],
            vec![reserved, duplicate, model.clone()],
        ] {
            let legacy = wire_id(&model.id);
            let mut map = BTreeMap::from([(legacy.clone(), model.id.clone())]);
            let (named, chosen) = named_catalog(&catalog, &model.id, &mut map);
            assert_eq!(chosen, "Zeta");
            assert_eq!(map.get(&legacy), Some(&model.id));
            for row in named {
                assert!(!row.id.starts_with("vary-"));
                assert_eq!(row.name, row.id);
            }
            assert_eq!(map["Zeta (2)"], "vary-provider/c");
            assert_eq!(map["Zeta (3)"], "vary-provider/b");
            maps.push(map);
        }
        assert_eq!(maps[0], maps[1]);
    }

    #[test]
    fn parity_readable_ids_survive_renames_and_are_never_reassigned() {
        let mut first = Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            id: "vary-provider/a".into(),
            name: "Shared label".into(),
            context_window: None,
            compact_at: None,
            group: "Synthetic".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: false,
            icon: None,
        };
        let mut second = first.clone();
        second.id = "vary-provider/b".into();
        let mut map = BTreeMap::new();
        let (initial, _) = named_catalog(&[first.clone(), second.clone()], &first.id, &mut map);
        first.name = "Renamed".into();
        let (renamed, _) = named_catalog(&[first.clone(), second.clone()], &first.id, &mut map);
        assert_eq!(initial[0].id, renamed[0].id);
        let (remaining, _) = named_catalog(&[second], &first.id, &mut map);
        assert_eq!(remaining[0].id, initial[1].id);
        assert_eq!(map[&initial[0].id], first.id);
    }

    #[test]
    fn parity_openclaw_string_model_connects_and_restores() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("openclaw.json");
        let original = json!({"agents":{"defaults":{"model":"synthetic/native","modelPolicy":{"allow":["synthetic/*"]}}}}).to_string();
        std::fs::write(&path, &original).map_err(|_| FAILED)?;
        let model = Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            id: "vary-provider/test".into(),
            name: "Synthetic".into(),
            context_window: None,
            compact_at: None,
            group: "Synthetic".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: false,
            icon: None,
        };
        let file = edit(
            "openclaw",
            path.clone(),
            &[model],
            "http://127.0.0.1:1/connections/openclaw",
            "synthetic-local",
            "vary-provider/test",
        )?;
        file.write()?;
        let installed: Value =
            json5::from_str(&std::fs::read_to_string(&path).map_err(|_| FAILED)?)
                .map_err(|_| FAILED)?;
        assert_eq!(
            installed["agents"]["defaults"]["model"],
            "varyai/vary-provider/test"
        );
        assert!(installed
            .pointer("/agents/defaults/modelPolicy/allow")
            .and_then(Value::as_array)
            .is_some_and(|allow| allow.contains(&json!("varyai/*"))));
        file.restore()?;
        assert_eq!(std::fs::read_to_string(path).map_err(|_| FAILED)?, original);
        Ok(())
    }

    #[test]
    fn deepseek_desktop_projection_is_readable_reversible_and_keeps_foreign_edits(
    ) -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = root.path().join("cordis.patch.yml");
        let original =
            "# Desktop customization\n- id: another-plugin\n  config:\n    enabled: true\n";
        std::fs::write(&path, original).map_err(|_| FAILED)?;
        let catalog = vec![Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            id: "vary-provider/synthetic-route".into(),
            name: "Readable Model · Supplier · VaryAI".into(),
            context_window: Some(128000),
            compact_at: None,
            group: "supplier".into(),
            reasoning_levels: vec!["none".into(), "high".into(), "max".into(), "ultra".into()],
            reasoning: true,
            default_reasoning_level: Some("high".into()),
            images: true,
            icon: None,
        }];
        let projection = edit(
            "deepseek-harness",
            path.clone(),
            &catalog,
            "http://127.0.0.1:1/connections/deepseek-harness",
            "synthetic-only",
            &catalog[0].id,
        )
        .map_err(|_| "DeepSeek projection preparation failed")?;
        projection
            .write()
            .map_err(|_| "DeepSeek projection write failed")?;
        let live = std::fs::read_to_string(&path).map_err(|_| FAILED)?;
        assert!(live.starts_with(original));
        let doc = crate::services::deepseek_harness::parse(&live)?;
        let helper = path.with_file_name("varyai-harness-session-id.mjs");
        assert!(!helper.exists());
        assert!(
            live.contains("id: agent-default-model"),
            "the chosen starting model reaches Harness"
        );
        let provider = &doc["providers"]["varyai-provider-shared-catalog"]["config"]["providers"]
            ["varyai-shared-catalog"];
        assert_eq!(provider["api"], "openai-completions");
        assert_eq!(provider["models"][0]["name"], catalog[0].name);
        assert_eq!(provider["models"][0]["input"], json!(["text", "image"]));
        assert_eq!(
            provider["models"][0]["reasoningEfforts"],
            json!({"off":"none","high":"high","max":"ultra"})
        );
        assert!(projection
            .intact()
            .map_err(|_| "DeepSeek initial ownership read failed")?);
        let changed = live.replacen("enabled: true", "enabled: false", 1);
        std::fs::write(&path, &changed).map_err(|_| FAILED)?;
        assert!(projection
            .intact()
            .map_err(|_| "DeepSeek foreign-edit ownership read failed")?);
        projection
            .restore()
            .map_err(|_| "DeepSeek projection restore failed")?;
        assert_eq!(
            std::fs::read_to_string(&path).map_err(|_| FAILED)?,
            original.replacen("enabled: true", "enabled: false", 1)
        );
        let missing = root.path().join("missing-profile.yml");
        let empty = edit(
            "deepseek-harness",
            missing.clone(),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            &catalog[0].id,
        )?;
        empty.write()?;
        empty.restore()?;
        assert!(
            !missing.exists(),
            "disconnect restores an absent profile file"
        );
        let baseline = "- id: agent-default-model\n  config:\n    provider: deepseek-official\n    model: deepseek-flash\n";
        std::fs::write(&path, baseline).map_err(|_| FAILED)?;
        let selected = edit(
            "deepseek-harness",
            path.clone(),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-only",
            &catalog[0].id,
        )?;
        selected.write()?;
        selected.restore()?;
        assert_eq!(
            std::fs::read_to_string(&path).map_err(|_| FAILED)?,
            baseline
        );
        let mut models = catalog.clone();
        let mut second = models[0].clone();
        second.id = "vary-provider/another-model".into();
        second.name = "Another Model · VaryAI".into();
        models.push(second);
        let choice = edit(
            "deepseek-harness",
            path.clone(),
            &models,
            "http://127.0.0.1:1",
            "synthetic-only",
            &models[1].id,
        )?;
        let manager = super::super::Manager {
            root: root.path().join("receipts"),
        };
        manager.install(Receipt {
            app: "deepseek-harness".into(),
            token: "synthetic-only".into(),
            model: models[1].id.clone(),
            model_map: Default::default(),
            visible_models: None,
            files: vec![choice],
            suspended: false,
            applied_at_ms: None,
        })?;
        let text = std::fs::read_to_string(&path).map_err(|_| FAILED)?;
        let mut native = crate::services::deepseek_harness::parse(&text)?;
        assert_eq!(
            crate::services::deepseek_harness::selection(&native),
            json!({"provider":"varyai-shared-catalog","model":models[1].id})
        );
        let external = json!({"provider":"deepseek-official","model":"native-choice"});
        crate::services::deepseek_harness::set_selection(&mut native, &external)?;
        std::fs::write(
            &path,
            crate::services::deepseek_harness::encode(&text, &native)?,
        )
        .map_err(|_| FAILED)?;
        assert!(manager.status("deepseek-harness")?.configured);
        manager.release_for_reapply("deepseek-harness")?;
        let restored = crate::services::deepseek_harness::parse(
            &std::fs::read_to_string(&path).map_err(|_| FAILED)?,
        )?;
        assert_eq!(
            crate::services::deepseek_harness::selection(&restored),
            external
        );
        assert!(restored["providers"].as_object().ok_or(FAILED)?.is_empty());
        let choice = edit(
            "deepseek-harness",
            path.clone(),
            &models,
            "http://127.0.0.1:1",
            "synthetic-only",
            &models[1].id,
        )?;
        manager.install(Receipt {
            app: "deepseek-harness".into(),
            token: "synthetic-only".into(),
            model: models[1].id.clone(),
            model_map: Default::default(),
            visible_models: None,
            files: vec![choice],
            suspended: false,
            applied_at_ms: None,
        })?;
        let text = std::fs::read_to_string(&path).map_err(|_| FAILED)?;
        let mut native = crate::services::deepseek_harness::parse(&text)?;
        crate::services::deepseek_harness::set_selection(
            &mut native,
            &json!({"provider":"varyai-shared-catalog","model":models[0].id}),
        )?;
        std::fs::write(
            &path,
            crate::services::deepseek_harness::encode(&text, &native)?,
        )
        .map_err(|_| FAILED)?;
        manager.release_for_reapply("deepseek-harness")?;
        let restored = crate::services::deepseek_harness::parse(
            &std::fs::read_to_string(&path).map_err(|_| FAILED)?,
        )?;
        assert_eq!(
            crate::services::deepseek_harness::selection(&restored),
            external,
            "removing a managed provider must not leave its default dangling"
        );
        Ok(())
    }
    #[test]
    fn shared_kimi_qwen_and_zcode_use_readable_models_and_keep_route_mappings() -> Result<(), String>
    {
        let catalog = vec![
            Model {
                api: "openai-completions",
                native_model: None,
                output_tokens: None,
                cost: None,
                icon: None,
                id: "vary-provider/route-hash-a".into(),
                name: "Synthetic Model · Supplier · VaryAI".into(),
                context_window: Some(200000),
                compact_at: None,
                group: "supplier".into(),
                reasoning_levels: vec!["low".into(), "high".into()],
                reasoning: true,
                default_reasoning_level: Some("low".into()),
                images: true,
            },
            Model {
                api: "openai-completions",
                native_model: None,
                output_tokens: None,
                cost: None,
                icon: None,
                id: "vary-provider/route-hash-b".into(),
                name: "Synthetic Model · Supplier · VaryAI".into(),
                context_window: None,
                compact_at: None,
                group: "supplier".into(),
                reasoning_levels: vec![],
                reasoning: false,
                default_reasoning_level: None,
                images: false,
            },
        ];
        for app in ["kimi", "qwen", "zcode"] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let path = dir.path().join("client-config");
            let original = if app == "kimi" {
                "theme='light'\n"
            } else if app == "zcode" {
                r#"{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[]},"modelConfigRules":{"providerModelRules":[]}}}"#
            } else {
                r#"{"theme":"light"}"#
            };
            std::fs::write(&path, original).map_err(|_| FAILED)?;
            let legacy = edit(
                app,
                path.clone(),
                &catalog,
                "http://127.0.0.1:1/connections/test",
                "synthetic-token",
                &catalog[0].id,
            )?;
            legacy.write()?;
            let mut receipt = Receipt {
                app: app.into(),
                token: "synthetic-token".into(),
                model: catalog[0].id.clone(),
                model_map: Default::default(),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            };
            crate::services::agent_clients::with_test_config(&path, || {
                build(
                    app,
                    &catalog,
                    "http://127.0.0.1:1/connections/test",
                    "synthetic-token",
                    &catalog[0].id,
                    &mut receipt,
                    None,
                )
            })?;
            assert_eq!(
                receipt.model_map.get(&catalog[0].name),
                Some(&catalog[0].id),
                "{app}"
            );
            assert_eq!(
                receipt.model_map.get(&format!("{} (2)", catalog[1].name)),
                Some(&catalog[1].id)
            );
            let installed = &receipt.files[0].installed;
            assert!(!installed.to_string().contains("route-hash"), "{app}");
            match app {
                "kimi" => {
                    let selected = installed["default_model"].as_str().ok_or(FAILED)?;
                    assert_eq!(selected, catalog[0].name);
                    assert!(installed["models"]
                        .as_object()
                        .ok_or(FAILED)?
                        .values()
                        .all(|row| row["max_context_size"].as_u64().is_some_and(|n| n > 0)));
                    assert_eq!(
                        installed["models"][format!("{} (2)", catalog[1].name)]["max_context_size"],
                        json!(128_000)
                    );
                    assert_eq!(catalog[1].context_window, None);
                    assert_eq!(installed["models"][selected]["model"], catalog[0].name);
                    assert_eq!(
                        installed["models"][selected]["support_efforts"],
                        json!(["low", "high"])
                    );
                }
                "qwen" => assert_eq!(installed["model"]["name"], catalog[0].name),
                "zcode" => {
                    let selection = &installed["config"]["defaultModelSelection"];
                    assert_eq!(selection["modelId"], catalog[0].name);
                    assert_eq!(selection["options"]["reasoningLevel"], "low");
                    for (saved, expected) in [(None, "low"), (Some("high"), "high")] {
                        let mut prior = receipt.clone();
                        let selection = prior.files[0].installed["config"]["defaultModelSelection"]
                            .as_object_mut()
                            .ok_or(FAILED)?;
                        if let Some(level) = saved {
                            selection.insert("options".into(), json!({"reasoningLevel":level}));
                        } else {
                            selection.remove("options");
                        }
                        let mut refreshed = receipt.clone();
                        super::super::selection::preserve(&prior, &mut refreshed)?;
                        assert_eq!(
                            refreshed.files[0].installed["config"]["defaultModelSelection"]
                                ["options"]["reasoningLevel"],
                            expected
                        );
                    }
                    let without_levels = edit(
                        app,
                        path.clone(),
                        &catalog,
                        "http://127.0.0.1:1/connections/test",
                        "synthetic-token",
                        &catalog[1].id,
                    )?;
                    assert_eq!(
                        without_levels.installed["config"]["defaultModelSelection"]["options"]
                            ["reasoningLevel"],
                        "disabled"
                    );
                    let rows = without_levels.installed["config"]["modelConfigRules"]
                        ["providerModelRules"]
                        .as_array()
                        .ok_or(FAILED)?;
                    assert!(rows.iter().any(|row| {
                        row["modelId"] == catalog[1].id
                            && row["config"]["optionSpecs"]["reasoningLevel"]["values"]
                                == json!(["disabled"])
                    }));
                }
                _ => unreachable!(),
            }
            receipt.files[0].write()?;
            let mut repeated = receipt.clone();
            repeated.files.clear();
            crate::services::agent_clients::with_test_config(&path, || {
                build(
                    app,
                    &catalog,
                    "http://127.0.0.1:1/connections/test",
                    "synthetic-token",
                    &catalog[0].id,
                    &mut repeated,
                    None,
                )
            })?;
            assert_eq!(
                receipt.files[0].installed, repeated.files[0].installed,
                "{app} refresh"
            );
        }
        Ok(())
    }
    #[test]
    fn grok_long_conversations_use_compaction_without_shrinking_the_shared_capacity(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let mut catalog = vec![Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            icon: None,
            id: "auto/shared".into(),
            name: "Shared".into(),
            context_window: Some(1_000_000),
            compact_at: Some(272_000),
            group: "routing".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: true,
        }];
        let path = dir.path().join("grok.toml");
        let projection = edit(
            "grokbuild",
            path.clone(),
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-local",
            &catalog[0].id,
        )?;
        let key = catalog[0].name.clone();
        assert_eq!(
            projection.installed["model"][&key]["context_window"],
            272_000
        );
        assert_eq!(catalog[0].context_window, Some(1_000_000));
        catalog[0].compact_at = None;
        let full = edit(
            "grokbuild",
            path,
            &catalog,
            "http://127.0.0.1:1",
            "synthetic-local",
            &catalog[0].id,
        )?;
        assert_eq!(full.installed["model"][&key]["context_window"], 1_000_000);
        Ok(())
    }
    #[test]
    fn eight_native_projections_are_private_reversible_and_refreshable() -> Result<(), String> {
        let catalog = vec![Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            icon: None,
            id: "auto/shared".into(),
            name: "Shared".into(),
            context_window: Some(1_000_000),
            compact_at: None,
            group: "routing".into(),
            reasoning_levels: vec!["none".into(), "low".into(), "high".into()],
            reasoning: true,
            default_reasoning_level: None,
            images: true,
        }];
        for app in [
            "gemini",
            "grokbuild",
            "openclaw",
            "hermes",
            "qoder",
            "kimi",
            "qwen",
            "zcode",
        ] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let path = dir.path().join("native");
            let original = match app {
                "gemini" => "# keep\nTHEME=light\n",
                "grokbuild" | "kimi" => "# keep\ntheme='light'\n",
                "hermes" => "# keep\ntheme: light\nproviders:\n  native:\n    base_url: https://synthetic.invalid/v1\n    session_affinity_header: x-native-conversation\n  varyai:\n    session_affinity_header: x-previous-affinity\n    extra_headers: {X-Synthetic: keep}\n",
                _ => "{\"theme\":\"light\"}",
            };
            std::fs::write(&path, original).map_err(|_| FAILED)?;
            if app == "zcode" {
                std::fs::write(&path, r#"{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[]},"modelConfigRules":{"providerModelRules":[]}}}"#).map_err(|_| FAILED)?;
            }
            let baseline = std::fs::read_to_string(&path).map_err(|_| FAILED)?;
            let projection = edit(
                app,
                path.clone(),
                &catalog,
                "http://127.0.0.1:1/connections/test",
                "synthetic-local",
                &catalog[0].id,
            )?;
            projection.write()?;
            assert!(projection.intact()?, "{app}");
            let installed = &projection.installed;
            match app {
                "hermes" => {
                    assert_eq!(
                        installed["providers"]["varyai"]["session_affinity_header"],
                        "x-vary-hermes-session-id"
                    );
                    assert_eq!(
                        installed["providers"]["native"]["session_affinity_header"],
                        "x-native-conversation"
                    );
                    assert_eq!(
                        installed["providers"]["varyai"]["extra_headers"]["X-Synthetic"],
                        "keep"
                    );
                }
                "grokbuild" => assert_eq!(
                    installed["model"][&catalog[0].name]["reasoning_efforts"],
                    json!(["none", "low", "high"])
                ),
                "openclaw" => assert_eq!(
                    installed["models"]["providers"]["varyai"]["models"][0]["reasoning"],
                    true
                ),
                "qoder" => assert_eq!(
                    installed["providers"]["varyai"]["models"][0]["capabilities"]["thinking"]
                        ["supportedEffortLevels"],
                    json!(["low", "high"])
                ),
                "kimi" => assert_eq!(
                    installed["models"][catalog[0].id.clone()]["support_efforts"],
                    json!(["low", "high"])
                ),
                "zcode" => assert_eq!(
                    installed["config"]["modelConfigRules"]["providerModelRules"][0]["config"]
                        ["optionSpecs"]["reasoningLevel"]["values"],
                    json!(["disabled", "low", "high"])
                ),
                _ => {}
            }
            let repeated = edit(
                app,
                path.clone(),
                &catalog,
                "http://127.0.0.1:1/connections/test",
                "synthetic-local",
                &catalog[0].id,
            )?;
            assert!(projection.installed == repeated.installed, "{app}");
            let mut renamed = catalog.clone();
            renamed[0].id = "provider/other".into();
            renamed[0].context_window = None;
            let mut refreshed = edit(
                app,
                path.clone(),
                &renamed,
                "http://127.0.0.1:2/connections/test",
                "synthetic-local",
                &renamed[0].id,
            )?;
            refreshed.write()?;
            if app == "kimi" {
                assert!(refreshed.installed["models"]
                    .as_object()
                    .is_some_and(|rows| rows
                        .values()
                        .filter(|row| row["provider"] == "Vary AI")
                        .all(|row| row["max_context_size"] == json!(128_000))));
            }
            if app == "zcode" {
                assert!(refreshed
                    .installed
                    .pointer("/config/modelConfigRules/providerModelRules")
                    .and_then(Value::as_array)
                    .is_some_and(|rows| rows
                        .iter()
                        .filter(|row| row["providerId"] == "varyai-shared-catalog")
                        .all(|row| row.pointer("/config/properties/contextWindow").is_none())));
            }
            refreshed.original = projection.original.clone();
            refreshed.fields.extend(projection.fields.iter().cloned());
            refreshed.fields.sort();
            refreshed.fields.dedup();
            refreshed.restore()?;
            assert_eq!(
                std::fs::read_to_string(&path).map_err(|_| FAILED)?,
                baseline,
                "{app} refresh"
            );
            projection.write()?;
            projection.restore()?;
            assert_eq!(
                std::fs::read_to_string(&path).map_err(|_| FAILED)?,
                baseline,
                "{app}"
            );
        }
        Ok(())
    }

    #[test]
    fn deepseek_real_world_empty_patch_layer_and_grant_credentials_round_trip() -> Result<(), String>
    {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let profile_dir = root.path().join("profiles").join("desktop");
        std::fs::create_dir_all(&profile_dir).map_err(|_| FAILED)?;
        let path = profile_dir.join("cordis.patch.yml");
        // Exact real-world content: 3 comment lines + empty YAML array.
        let cordis_source = "# Your patch layer for this dsh profile, applied after every bundle layer:\n# a top-level YAML array of loader patch entries (id-targeted config\n# overrides, disables, and insert lists; `!!js` expressions allowed).\n[]\n";
        std::fs::write(&path, cordis_source).map_err(|_| FAILED)?;
        // Exact real-world credentials: version + records, no refs key.
        let cred_path = root.path().join(".credentials.yaml");
        let cred_source = "version: 1\nrecords:\n  client-connection/browser-session:\n    kind: grant\n    payload:\n      version: 1\n      secret: synthetic-test-secret\n";
        std::fs::write(&cred_path, cred_source).map_err(|_| FAILED)?;
        // An unrelated script beside the profile is not connection state.
        let session_path = path.with_file_name("varyai-harness-session-id.mjs");
        std::fs::write(&session_path, "synthetic unmanaged script").map_err(|_| FAILED)?;

        let catalog = vec![Model {
            api: "openai-completions",
            native_model: None,
            output_tokens: None,
            cost: None,
            icon: None,
            id: "vary-provider/model-test123".into(),
            name: "Test Model · Supplier · VaryAI".into(),
            context_window: Some(128000),
            compact_at: None,
            group: "supplier".into(),
            reasoning_levels: vec!["none".into()],
            reasoning: false,
            default_reasoning_level: None,
            images: false,
        }];

        // Use full projections::build path with test config override.
        crate::services::agent_clients::with_test_config(&path, || {
            let mut receipt = Receipt {
                app: "deepseek-harness".into(),
                token: "synthetic-test-token".into(),
                model: catalog[0].id.clone(),
                model_map: Default::default(),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: Some(chrono::Utc::now().timestamp_millis()),
            };
            build(
                "deepseek-harness",
                &catalog,
                "http://127.0.0.1:1/connections/deepseek-harness",
                "synthetic-test-token",
                &catalog[0].id,
                &mut receipt,
                None,
            )
            .map_err(|e| format!("projections::build failed: {e}"))
            .unwrap();

            // Now install via Manager (receipt write + file writes).
            let manager = super::super::Manager {
                root: root.path().join("receipts"),
            };
            std::fs::create_dir_all(&manager.root)
                .map_err(|_| FAILED)
                .unwrap();
            manager
                .install(receipt)
                .map_err(|e| format!("install failed: {e}"))
                .unwrap();
        });

        // Verify the cordis file was updated correctly.
        let live = std::fs::read_to_string(&path).map_err(|_| FAILED)?;
        assert!(live.starts_with("# Your patch layer"), "comments preserved");
        let doc = crate::services::deepseek_harness::parse(&live)?;
        assert!(
            doc["providers"]
                .as_object()
                .ok_or(FAILED)?
                .contains_key("varyai-provider-shared-catalog"),
            "provider registered"
        );

        // Verify the credentials file was updated correctly.
        let cred_live = std::fs::read_to_string(&cred_path).map_err(|_| FAILED)?;
        assert!(
            cred_live.contains("VARYAI_HARNESS_GATEWAY_KEY"),
            "refs key added"
        );
        assert!(cred_live.contains("synthetic-test-token"), "token written");

        // The connection does not modify an existing script.
        let session_live = std::fs::read_to_string(&session_path).map_err(|_| FAILED)?;
        assert_eq!(
            session_live, "synthetic unmanaged script",
            "session file unchanged"
        );

        Ok(())
    }

    #[test]
    fn deepseek_harness_keeps_stable_model_ids_across_label_changes_and_reconnects(
    ) -> Result<(), String> {
        let root = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = root.path().join("profiles/desktop/cordis.patch.yml");
        std::fs::create_dir_all(path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
        std::fs::write(&path, "").map_err(|_| FAILED)?;
        let mut catalog = vec![Model {
            api: "openai-completions",
            native_model: Some("glm-5.3-flash".into()),
            output_tokens: Some(4096),
            cost: None,
            id: "vary-provider/model-stable-1".into(),
            name: "GLM-5.3-Flash · OldProvider".into(),
            context_window: Some(128_000),
            compact_at: None,
            group: "OldProvider".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: true,
            icon: None,
        }];
        let mut first_receipt = Receipt {
            app: "deepseek-harness".into(),
            token: "synthetic-test-token".into(),
            model: catalog[0].id.clone(),
            model_map: Default::default(),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        };
        crate::services::agent_clients::with_test_config(&path, || {
            build(
                "deepseek-harness",
                &catalog,
                "http://127.0.0.1:1/connections/deepseek-harness",
                "synthetic-test-token",
                &catalog[0].id,
                &mut first_receipt,
                None,
            )
        })?;
        catalog[0].name = "GLM-5.3-Flash · RenamedProvider".into();
        catalog[0].group = "RenamedProvider".into();
        let mut second_receipt = Receipt {
            app: "deepseek-harness".into(),
            token: "synthetic-test-token".into(),
            model: catalog[0].id.clone(),
            model_map: Default::default(),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        };
        crate::services::agent_clients::with_test_config(&path, || {
            build(
                "deepseek-harness",
                &catalog,
                "http://127.0.0.1:1/connections/deepseek-harness",
                "synthetic-test-token",
                &catalog[0].id,
                &mut second_receipt,
                None,
            )
        })?;
        let cordis = second_receipt
            .files
            .iter()
            .find(|file| matches!(file.format, Format::Cordis))
            .ok_or(FAILED)?;
        let projected_models = cordis.installed["providers"]["varyai-provider-shared-catalog"]
            ["config"]["providers"]["varyai-shared-catalog"]["models"]
            .as_array()
            .ok_or(FAILED)?;
        assert_eq!(projected_models[0]["id"], "vary-provider/model-stable-1");
        assert_eq!(
            projected_models[0]["name"],
            "GLM-5.3-Flash · RenamedProvider"
        );
        assert_eq!(
            cordis.installed["selection"][0]["config"]["model"],
            "vary-provider/model-stable-1"
        );
        Ok(())
    }
}

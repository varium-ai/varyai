use super::{error, AppError, AppState, AppType, Provider};
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn configuration_paths(app: &AppType) -> Result<Vec<PathBuf>, AppError> {
    Ok(match app {
        AppType::Claude => vec![
            varyai_backend::config::get_claude_settings_path(),
            varyai_backend::config::get_default_claude_mcp_path(),
        ],
        AppType::ClaudeDesktop => {
            varyai_backend::claude_desktop_config::profile_configuration_paths()?
        }
        AppType::Codex => vec![
            varyai_backend::codex_config::get_codex_auth_path(),
            varyai_backend::codex_config::get_codex_config_path(),
            varyai_backend::codex_config::get_codex_model_catalog_path(),
            varyai_backend::codex_config::get_codex_managed_oauth_live_auth_marker_path(),
        ],
        AppType::Gemini => vec![
            varyai_backend::gemini_config::get_gemini_env_path(),
            varyai_backend::gemini_config::get_gemini_settings_path(),
        ],
        AppType::GrokBuild => vec![varyai_backend::grok_config::get_grok_config_path()],
        AppType::OpenCode => vec![
            varyai_backend::opencode_config::get_opencode_config_path(),
            varyai_backend::opencode_config::get_opencode_env_path(),
        ],
        AppType::OpenClaw => vec![varyai_backend::openclaw_config::get_openclaw_config_path()],
        AppType::Hermes => vec![varyai_backend::hermes_config::get_hermes_config_path()],
        AppType::Pi => vec![
            varyai_backend::pi_config::get_pi_models_path()?,
            varyai_backend::pi_config::get_pi_settings_path()?,
        ],
        AppType::WorkBuddy => vec![
            varyai_backend::workbuddy_config::get_workbuddy_config_path(),
            varyai_backend::workbuddy_config::ownership_path(),
        ],
        AppType::WorkBuddyAi => {
            vec![varyai_backend::workbuddy_config::get_workbuddy_ai_config_path()]
        }
        AppType::Qoder => vec![varyai_backend::qoder_config::path()],
        AppType::Kimi | AppType::Qwen | AppType::ZCode | AppType::DeepSeekHarness => {
            vec![varyai_backend::services::agent_clients::config_path(
                app.as_str(),
            )?]
        }
        // TRAE has no file adapter. Profiles save local selection separately
        // from best-effort delivery to an already connected bridge.
        AppType::Trae | AppType::TraeIntl => vec![],
        AppType::BosAgent | AppType::T3Code | AppType::DoubaoWork => {
            return Err(error("nativeLoginOnly"))
        }
        AppType::Glm => return Err(error("nativeConfigUnsupported")),
    })
}

pub fn enabled(state: &AppState, app: &AppType) -> Result<Vec<String>, AppError> {
    match app {
        AppType::OpenCode => Ok(varyai_backend::opencode_config::get_providers()?
            .keys()
            .cloned()
            .collect()),
        AppType::OpenClaw => Ok(varyai_backend::openclaw_config::get_providers()?
            .keys()
            .cloned()
            .collect()),
        AppType::Hermes => Ok(varyai_backend::hermes_config::get_providers()?
            .keys()
            .cloned()
            .collect()),
        AppType::Pi => Ok(varyai_backend::pi_config::read_pi_native_providers()?
            .keys()
            .cloned()
            .collect()),
        AppType::Qoder => varyai_backend::services::provider::get_qoder_live_provider_ids(state),
        AppType::WorkBuddy => {
            varyai_backend::services::provider::get_workbuddy_live_provider_ids(state)
        }
        _ => Ok(state
            .db
            .get_all_providers(app.as_str())?
            .values()
            .filter(|p| {
                p.meta.as_ref().and_then(|m| m.live_config_managed) == Some(true)
                    && p.category.as_deref() != Some("official")
            })
            .map(|p| p.id.clone())
            .collect()),
    }
}

// Persist only model-related fields, never provider credentials or endpoints.
fn safe_models(value: &Value) -> Value {
    match value {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(key, _)| {
                    let k = key.to_ascii_lowercase();
                    ![
                        "key",
                        "auth",
                        "bearer",
                        "secret",
                        "password",
                        "credential",
                        "access_token",
                        "refresh_token",
                        "accesstoken",
                        "refreshtoken",
                        "cookie",
                        "header",
                        "url",
                        "endpoint",
                        "command",
                        "env",
                    ]
                    .iter()
                    .any(|word| k.contains(word))
                })
                .map(|(k, v)| (k.clone(), safe_models(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(safe_models).collect()),
        v => v.clone(),
    }
}
pub fn live_provider(app: &AppType, provider: &Provider) -> Result<Provider, AppError> {
    let value = match app {
        AppType::Pi => varyai_backend::pi_config::read_pi_native_provider(&provider.id)?,
        AppType::OpenCode => varyai_backend::opencode_config::get_providers()?
            .get(&provider.id)
            .cloned(),
        AppType::OpenClaw => varyai_backend::openclaw_config::get_providers()?
            .get(&provider.id)
            .cloned(),
        AppType::Hermes => varyai_backend::hermes_config::get_providers()?
            .get(&provider.id)
            .cloned(),
        AppType::Qoder => varyai_backend::qoder_config::providers()?
            .get(&varyai_backend::qoder_config::native_id(&provider.id))
            .cloned(),
        _ => None,
    };
    let mut p = provider.clone();
    if let Some(value) = value {
        p.settings_config = value;
    }
    Ok(p)
}

pub fn provider_models(provider: &Provider) -> Value {
    let config = &provider.settings_config;
    let mut m = serde_json::Map::new();
    for key in [
        "model",
        "models",
        "modelCatalog",
        "modelName",
        "defaultModel",
        "small_model",
        "reasoning_effort",
    ] {
        m.insert(key.into(), safe_models(&config[key]));
    }
    json!(m)
}
fn merge_models(existing: &Value, saved: &Value) -> Value {
    match (existing, saved) {
        (Value::Object(a), Value::Object(b)) => {
            let mut m = a.clone();
            for (k, v) in b {
                m.insert(k.clone(), merge_models(a.get(k).unwrap_or(&Value::Null), v));
            }
            json!(m)
        }
        (Value::Array(a), Value::Array(b)) => json!(b
            .iter()
            .map(|v| {
                fn identity(v: &Value) -> Option<&Value> {
                    v.get("id")
                        .or_else(|| v.get("model"))
                        .or_else(|| v.get("name"))
                }
                match identity(v).and_then(|id| a.iter().find(|old| identity(old) == Some(id))) {
                    Some(old) => merge_models(old, v),
                    None => v.clone(),
                }
            })
            .collect::<Vec<_>>()),
        (_, v) => v.clone(),
    }
}
pub fn with_provider_models(provider: &Provider, models: &Value) -> Result<Provider, AppError> {
    let mut p = provider.clone();
    let map = p
        .settings_config
        .as_object_mut()
        .ok_or_else(|| error("invalidConfig"))?;
    for key in [
        "model",
        "models",
        "modelCatalog",
        "modelName",
        "defaultModel",
        "small_model",
        "reasoning_effort",
    ] {
        if let Some(v) = models.get(key) {
            if v.is_null() {
                map.remove(key);
            } else {
                let existing = map.get(key).unwrap_or(&Value::Null);
                let saved = safe_models(v);
                let restored = if matches!(key, "models" | "modelCatalog") {
                    match saved.as_object() {
                        Some(models) => Value::Object(
                            models
                                .iter()
                                .map(|(id, model)| (id.clone(), merge_models(&existing[id], model)))
                                .collect(),
                        ),
                        None => merge_models(existing, &saved),
                    }
                } else {
                    merge_models(existing, &saved)
                };
                map.insert(key.into(), restored);
            }
        }
    }
    Ok(p)
}

fn selection_fields(app: &AppType) -> &'static [&'static str] {
    match app {
        AppType::OpenCode => &["model", "small_model"],
        AppType::Pi => &[
            "defaultProvider",
            "defaultModel",
            "enabledModels",
            "thinkingLevel",
        ],
        AppType::Qoder => &["model", "selectedModel", "defaultModel"],
        AppType::WorkBuddy => &["availableModels"],
        _ => &[],
    }
}
fn qwen_routes(
    state: &AppState,
) -> Result<Vec<varyai_backend::services::agent_clients::Route>, AppError> {
    futures::executor::block_on(state.db.get_live_backup("qwen"))?
        .map(|saved| {
            serde_json::from_str::<varyai_backend::services::agent_clients::Backup>(
                &saved.original_config,
            )
        })
        .transpose()
        .map(|backup| backup.map(|backup| backup.routes).unwrap_or_default())
        .map_err(|_| error("invalidConfig"))
}

fn qwen_profile_selection(
    doc: &varyai_backend::services::agent_clients::Document,
    saved: &Value,
    routes: &[varyai_backend::services::agent_clients::Route],
) -> Option<Value> {
    let upstream = |value: &Value| {
        routes
            .iter()
            .find(|route| value == &route.local)
            .map(|route| json!(route.upstream))
            .unwrap_or_else(|| value.clone())
    };
    let mut exact = Vec::new();
    let mut legacy = Vec::new();
    for (provider, models) in doc.value["modelProviders"].as_object()? {
        for model in models.as_array().into_iter().flatten() {
            if model["id"] != saved["model"]
                || (!saved["baseUrl"].is_null()
                    && upstream(&model["baseUrl"]) != upstream(&saved["baseUrl"]))
            {
                continue;
            }
            let protocol = doc.qwen_model_protocol(provider, model);
            let resolved = json!({"model":model["id"],"baseUrl":model["baseUrl"],"auth":protocol});
            if saved["auth"] == protocol {
                exact.push(resolved);
            } else if saved["auth"] == "openai" && protocol == "openai-responses" {
                legacy.push(resolved);
            }
        }
    }
    // Prefer the exact wire API. Migrate old OpenAI selectors only when one
    // native identity matches, never guessing between providers or endpoints.
    let mut matches = if exact.is_empty() { legacy } else { exact };
    (matches.len() == 1).then(|| matches.remove(0))
}

pub fn selection(state: &AppState, app: &AppType) -> Result<Value, AppError> {
    if varyai_backend::services::agent_clients::supported(app.as_str()) {
        let mut doc = varyai_backend::services::agent_clients::Document::read(
            app.as_str(),
            &varyai_backend::services::agent_clients::config_path(app.as_str())?,
        )?;
        if *app == AppType::Qwen {
            // Profile identities survive proxy ports and route IDs changing.
            doc.restore(&qwen_routes(state)?)?;
            let saved = doc.selection("qwen");
            return Ok(qwen_profile_selection(&doc, &saved, &[]).unwrap_or(saved));
        }
        return Ok(doc.selection(app.as_str()));
    }
    if *app == AppType::OpenClaw {
        return Ok(
            json!({"model":varyai_backend::openclaw_config::get_default_model()?,"catalog":varyai_backend::openclaw_config::get_model_catalog()?}),
        );
    }
    if *app == AppType::Hermes {
        return Ok(safe_models(
            &serde_json::to_value(varyai_backend::hermes_config::get_model_config()?)
                .map_err(|_| error("invalidConfig"))?,
        ));
    }
    let fields = selection_fields(app);
    if fields.is_empty() {
        return Ok(Value::Null);
    }
    let paths = configuration_paths(app)?;
    let path = if *app == AppType::Pi {
        &paths[1]
    } else {
        &paths[0]
    };
    let source = match std::fs::read_to_string(path) {
        Ok(s) => json5::from_str::<Value>(&s).map_err(|_| error("invalidConfig"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(_) => return Err(error("readFailed")),
    };
    Ok(json!(fields
        .iter()
        .map(|key| (key.to_string(), source[*key].clone()))
        .collect::<serde_json::Map<_, _>>()))
}

pub fn selection_for_provider(
    state: &AppState,
    app: &AppType,
    provider: &Provider,
) -> Result<Value, AppError> {
    let mut saved = selection(state, app)?;
    if *app == AppType::WorkBuddy && provider.category.as_deref() != Some("official") {
        let config = &provider.settings_config;
        let ids: Vec<_> = config["models"]
            .as_array()
            .map(|models| {
                models
                    .iter()
                    .filter_map(|model| model["id"].as_str())
                    .collect()
            })
            .unwrap_or_else(|| config["id"].as_str().into_iter().collect());
        if let Some(available) = saved["availableModels"].as_array_mut() {
            available.retain(|value| value.as_str().is_some_and(|id| ids.contains(&id)));
        }
    }
    Ok(saved)
}
pub fn apply_selection(state: &AppState, app: &AppType, saved: &Value) -> Result<(), AppError> {
    if varyai_backend::services::agent_clients::supported(app.as_str()) {
        let path = varyai_backend::services::agent_clients::config_path(app.as_str())?;
        let mut doc = varyai_backend::services::agent_clients::Document::read(app.as_str(), &path)?;
        let native_default = *app == AppType::Qwen
            && (saved["model"].is_null() && saved["auth"].is_null()
                || saved["auth"].as_str().is_some_and(|auth| {
                    !matches!(auth, "openai" | "anthropic" | "openai-responses")
                }))
            || *app == AppType::DeepSeekHarness
                && saved["provider"]
                    .as_str()
                    .is_some_and(|provider| !provider.starts_with("varyai-"))
            || *app == AppType::ZCode
                && saved["providerId"]
                    .as_str()
                    .is_some_and(|id| !id.starts_with("varyai-"));
        let resolved;
        let saved = if *app == AppType::Qwen && !saved.is_null() && !native_default {
            resolved = qwen_profile_selection(&doc, saved, &qwen_routes(state)?)
                .ok_or_else(|| error("nativeModelMissing"))?;
            &resolved
        } else {
            saved
        };
        if !saved.is_null() && !native_default && !doc.selection_available(app.as_str(), saved) {
            return Err(error("nativeModelMissing"));
        }
        doc.set_selection(app.as_str(), saved)?;
        return doc.write(&path);
    }
    if *app == AppType::OpenClaw {
        let mut defaults =
            varyai_backend::openclaw_config::get_agents_defaults()?.unwrap_or_else(|| {
                varyai_backend::openclaw_config::OpenClawAgentsDefaults {
                    model: None,
                    models: None,
                    extra: Default::default(),
                }
            });
        defaults.model =
            serde_json::from_value(saved["model"].clone()).map_err(|_| error("invalidConfig"))?;
        defaults.models =
            serde_json::from_value(saved["catalog"].clone()).map_err(|_| error("invalidConfig"))?;
        varyai_backend::openclaw_config::set_agents_defaults(&defaults)?;
        return Ok(());
    }
    if *app == AppType::Hermes {
        if !saved.is_null() {
            varyai_backend::hermes_config::set_model_config(
                &serde_json::from_value(merge_models(
                    &serde_json::to_value(varyai_backend::hermes_config::get_model_config()?)
                        .map_err(|_| error("invalidConfig"))?,
                    saved,
                ))
                .map_err(|_| error("invalidConfig"))?,
            )?;
        } else {
            let mut defaults =
                varyai_backend::hermes_config::get_model_config()?.unwrap_or_default();
            defaults.default = None;
            defaults.provider = None;
            defaults.context_length = None;
            defaults.max_tokens = None;
            varyai_backend::hermes_config::set_model_config(&defaults)?;
        }
        return Ok(());
    }
    let fields = selection_fields(app);
    if fields.is_empty() {
        return Ok(());
    }
    let paths = configuration_paths(app)?;
    let path = if *app == AppType::Pi {
        &paths[1]
    } else {
        &paths[0]
    };
    let mut doc = match std::fs::read_to_string(path) {
        Ok(s) => json5::from_str::<Value>(&s).map_err(|_| error("invalidConfig"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(_) => return Err(error("readFailed")),
    };
    if *app == AppType::WorkBuddy && doc.is_array() {
        doc = json!({"models":doc});
    }
    let map = doc.as_object_mut().ok_or_else(|| error("invalidConfig"))?;
    for key in fields {
        if saved[*key].is_null() {
            map.remove(*key);
        } else {
            map.insert((*key).into(), saved[*key].clone());
        }
    }
    varyai_backend::config::atomic_write_private(
        path,
        serde_json::to_string_pretty(&doc)
            .map_err(|_| error("invalidConfig"))?
            .as_bytes(),
    )
}

pub fn grok_models(provider: &Provider) -> Result<Value, AppError> {
    let text = provider.settings_config["config"]
        .as_str()
        .unwrap_or_default();
    let config: toml::Value = text.parse().map_err(|_| error("invalidConfig"))?;
    let config = serde_json::to_value(config).map_err(|_| error("invalidConfig"))?;
    Ok(json!({"models":safe_models(&config["models"]),"model":safe_models(&config["model"])}))
}
pub fn with_grok_models(provider: &Provider, saved: &Value) -> Result<Provider, AppError> {
    let mut p = provider.clone();
    let mut doc = provider.settings_config["config"]
        .as_str()
        .unwrap_or_default()
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| error("invalidConfig"))?;
    if let Some(default) = saved["models"]["default"].as_str() {
        doc["models"]["default"] = toml_edit::value(default);
    }
    for (name, fields) in saved["model"].as_object().into_iter().flatten() {
        for key in ["model", "name", "api_backend", "context_window"] {
            if let Some(value) = fields.get(key) {
                if let Some(s) = value.as_str() {
                    doc["model"][name][key] = toml_edit::value(s);
                } else if let Some(i) = value.as_i64() {
                    doc["model"][name][key] = toml_edit::value(i);
                }
            }
        }
    }
    p.settings_config["config"] = json!(doc.to_string());
    Ok(p)
}

pub fn model_labels(value: &Value) -> Vec<String> {
    let mut result = Vec::new();
    match value {
        Value::String(s) => result.push(s.clone()),
        Value::Array(a) => {
            for v in a {
                result.extend(model_labels(v));
            }
        }
        Value::Object(m) => {
            for (key, v) in m {
                if ![
                    "context_window",
                    "contextWindow",
                    "maxTokens",
                    "api_backend",
                    "description",
                    "cost",
                    "input",
                    "output",
                    "temperature",
                    "top_p",
                    // Codex reasoning settings, never model identifiers.
                    "model_reasoning_effort",
                    "model_reasoning_summary",
                    "model_verbosity",
                ]
                .contains(&key.as_str())
                {
                    result.extend(model_labels(v));
                }
            }
        }
        _ => {}
    }
    result.sort();
    result.dedup();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_reasoning_settings_are_not_model_labels() {
        let labels = model_labels(&json!({
            "model": "gpt-5.1",
            "model_reasoning_effort": "high",
            "model_reasoning_summary": "none",
            "model_verbosity": "low"
        }));
        assert_eq!(labels, ["gpt-5.1"]);
    }

    #[test]
    fn qwen_profile_identity_preserves_protocol_endpoint_and_ambiguity_checks() {
        let doc = varyai_backend::services::agent_clients::Document::parse(
            "qwen",
            &json!({
                "modelProviders":{"openai":[
                    {"id":"same","baseUrl":"https://first.example/v1","wireApi":"chat"},
                    {"id":"same","baseUrl":"https://first.example/v1","wireApi":"responses"},
                    {"id":"same","baseUrl":"https://second.example/v1","wireApi":"chat"}
                ]}
            })
            .to_string(),
        )
        .unwrap();
        for auth in ["openai", "openai-responses"] {
            let saved = json!({"model":"same","baseUrl":"https://first.example/v1","auth":auth});
            assert_eq!(qwen_profile_selection(&doc, &saved, &[]), Some(saved));
        }
        assert!(
            qwen_profile_selection(&doc, &json!({"model":"same","auth":"openai"}), &[]).is_none()
        );
        assert!(qwen_profile_selection(
            &doc,
            &json!({"model":"same","baseUrl":"https://missing.example/v1","auth":"openai"}),
            &[]
        )
        .is_none());
        assert!(qwen_profile_selection(
            &doc,
            &json!({"model":"missing","baseUrl":"https://first.example/v1","auth":"openai"}),
            &[]
        )
        .is_none());
    }

    #[test]
    fn model_lists_restore_optional_fields_missing_from_current_provider() {
        let provider = Provider::with_id(
            "pi-company".into(),
            "Company".into(),
            json!({
                "apiKey": "provider-private",
                "models": [{"id": "saved-model", "apiKey": "model-private", "contextWindow": 8192}]
            }),
            None,
        );
        let original = provider.settings_config.clone();
        let restored = with_provider_models(
            &provider,
            &json!({"models": [{
                "id": "saved-model",
                "api": "openai-completions",
                "compat": {"supportsDeveloperRole": true},
                "contextWindow": 16384,
                "apiKey": "must-not-replace-credentials"
            }]}),
        )
        .expect("missing optional model fields must merge without panicking");

        assert_eq!(
            provider.settings_config, original,
            "preview must remain read-only"
        );
        assert_eq!(restored.settings_config["apiKey"], "provider-private");
        let model = &restored.settings_config["models"][0];
        assert_eq!(model["apiKey"], "model-private");
        assert_eq!(model["api"], "openai-completions");
        assert_eq!(model["compat"]["supportsDeveloperRole"], true);
        assert_eq!(model["contextWindow"], 16384);
    }

    #[test]
    fn model_maps_merge_new_nested_compatibility_fields_and_keep_existing_fields() {
        let provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"models": {"saved-model": {
                "apiKey": "private",
                "compat": {"supportsStore": false, "maxTokensField": "max_tokens"}
            }}}),
            None,
        );
        let restored = with_provider_models(
            &provider,
            &json!({"models": {"saved-model": {
                "api": "openai-completions",
                "compat": {"supportsDeveloperRole": true, "supportsStore": true}
            }}}),
        )
        .expect("new nested compatibility fields must merge without panicking");

        let model = &restored.settings_config["models"]["saved-model"];
        assert_eq!(model["apiKey"], "private");
        assert_eq!(model["api"], "openai-completions");
        assert_eq!(model["compat"]["supportsDeveloperRole"], true);
        assert_eq!(model["compat"]["supportsStore"], true);
        assert_eq!(model["compat"]["maxTokensField"], "max_tokens");
    }

    #[test]
    fn explicit_empty_native_selection_is_distinct_from_a_legacy_missing_snapshot() {
        use super::super::ProfileSelection;
        let selection: ProfileSelection = serde_json::from_value(
            json!({"app":"kimi","providerId":"p","models":{},"nativeModels":null}),
        )
        .unwrap();
        assert_eq!(selection.native_models, Some(Value::Null));
        let legacy: ProfileSelection =
            serde_json::from_value(json!({"app":"kimi","providerId":"p","models":{}})).unwrap();
        assert_eq!(legacy.native_models, None);
    }
    #[test]
    fn workbuddy_single_model_id_and_limits_are_part_of_the_snapshot() {
        let mut provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"id":"saved","name":"Saved","maxInputTokens":8192,"url":"https://example.test/v1/chat/completions","apiKey":"private"}),
            None,
        );
        let saved = super::super::model_settings(&AppType::WorkBuddy, &provider).unwrap();
        assert!(!saved.to_string().contains("private"));
        provider.settings_config["id"] = json!("later");
        provider.settings_config["maxInputTokens"] = json!(16384);
        let restored = super::super::with_models(&AppType::WorkBuddy, &provider, &saved).unwrap();
        assert_eq!(restored.settings_config["id"], "saved");
        assert_eq!(restored.settings_config["maxInputTokens"], 8192);
        assert_eq!(restored.settings_config["apiKey"], "private");
    }
    #[test]
    fn applying_a_model_map_removes_later_models_and_preserves_matching_auth() {
        let provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"models":{"saved":{"name":"Saved","apiKey":"secret"},"later":{"name":"Later"}}}),
            None,
        );
        let restored =
            with_provider_models(&provider, &json!({"models":{"saved":{"name":"Snapshot"}}}))
                .unwrap();
        assert!(restored.settings_config["models"].get("later").is_none());
        assert_eq!(
            restored.settings_config["models"]["saved"]["apiKey"],
            "secret"
        );
        assert_eq!(
            restored.settings_config["models"]["saved"]["name"],
            "Snapshot"
        );
    }
    #[test]
    fn model_lists_do_not_capture_credentials_and_restore_keeps_existing_auth() {
        let provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"apiKey":"root-private","models":[{"id":"a","name":"A","apiKey":"model-private","headers":{"Authorization":"bearer-private"},"auth":{"bearer":"private"},"contextWindow":8192,"maxTokens":4096,"access_token":"access-private","refreshToken":"refresh-private"}]}),
            None,
        );
        let saved = provider_models(&provider);
        let encoded = saved.to_string();
        assert!(!encoded.contains("private"));
        let restored = with_provider_models(&provider, &saved).unwrap();
        assert_eq!(restored.settings_config["apiKey"], "root-private");
        assert_eq!(
            restored.settings_config["models"][0]["apiKey"],
            "model-private"
        );
        assert_eq!(restored.settings_config["models"][0]["contextWindow"], 8192);
        assert_eq!(saved["models"][0]["maxTokens"], 4096);
    }
}

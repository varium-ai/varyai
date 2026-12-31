//! Native configuration for the next batch of local agents.

use crate::{config::atomic_write_private, error::AppError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Agents admitted by the transparent proxy using registered route receipts.
pub const APPS: &[&str] = &["kimi", "qwen", "zcode", "deepseek-harness", "glm"];
pub fn supported(app: &str) -> bool {
    APPS.contains(&app)
}

pub fn glm_native_config_unsupported() -> AppError {
    AppError::localized(
        "agents.glm_native_config_unsupported",
        "GLM 暂不支持本地供应商配置",
        "GLM does not expose a supported local provider configuration",
    )
}

fn invalid() -> AppError {
    AppError::localized(
        "agents.invalid_config",
        "客户端配置无效或版本尚不支持，原配置未修改",
        "Invalid or unsupported agent configuration; original configuration was not changed",
    )
}
#[cfg(any(test, feature = "test-support"))]
thread_local! {static TEST_CONFIG_PATH: std::cell::RefCell<Option<PathBuf>> = const {std::cell::RefCell::new(None)};}
#[cfg(any(test, feature = "test-support"))]
thread_local! {static TEST_QWEN_VERSION: std::cell::RefCell<Option<Option<String>>> = const {std::cell::RefCell::new(None)};}
#[cfg(any(test, feature = "test-support"))]
pub fn with_test_config<T>(path: &Path, run: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_CONFIG_PATH.with(|p| *p.borrow_mut() = None);
        }
    }
    TEST_CONFIG_PATH.with(|p| *p.borrow_mut() = Some(path.to_owned()));
    let _reset = Reset;
    run()
}
#[cfg(any(test, feature = "test-support"))]
pub fn with_test_qwen_version<T>(version: Option<&str>, run: impl FnOnce() -> T) -> T {
    struct Reset(Option<Option<String>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_QWEN_VERSION.with(|v| *v.borrow_mut() = self.0.take());
        }
    }
    let previous = TEST_QWEN_VERSION.with(|v| v.replace(Some(version.map(ToOwned::to_owned))));
    let _reset = Reset(previous);
    run()
}

pub fn version_uses_qwen_v1(version: &str) -> bool {
    version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .next()
        .and_then(|major| major.parse::<u64>().ok())
        .is_some_and(|major| major >= 1)
}

static QWEN_VERSION_DETECTOR: std::sync::OnceLock<fn() -> Option<String>> =
    std::sync::OnceLock::new();

/// Register the runtime Qwen CLI/desktop version detector provided by `varyai-ops`.
pub fn register_qwen_version_detector(detector: fn() -> Option<String>) {
    let _ = QWEN_VERSION_DETECTOR.set(detector);
}

fn detected_qwen_version() -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(override_version) = TEST_QWEN_VERSION.with(|v| v.borrow().clone()) {
        return override_version;
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        QWEN_VERSION_DETECTOR.get().and_then(|detect| detect())
    }
    #[cfg(any(test, feature = "test-support"))]
    {
        None
    }
}

pub fn qwen_uses_v1(value: &Value) -> bool {
    if let Some(version) = detected_qwen_version() {
        return version_uses_qwen_v1(&version);
    }
    value
        .get("providers")
        .and_then(Value::as_object)
        .is_some_and(|providers| !providers.is_empty())
        && value.get("modelProviders").is_none()
}

fn qwen_v1_provider_key(id: &str) -> String {
    if id == "shared-catalog" {
        "varyai".into()
    } else {
        format!("varyai-{id}")
    }
}
pub fn config_path(app: &str) -> Result<PathBuf, AppError> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(path) = TEST_CONFIG_PATH.with(|p| p.borrow().clone()) {
        return Ok(path);
    }
    let home = crate::config::get_home_dir();
    match app {
        "kimi" => Ok(std::env::var_os("KIMI_CODE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".kimi-code"))
            .join("config.toml")),
        "qwen" => Ok(std::env::var_os("QWEN_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".qwen"))
            .join("settings.json")),
        "zcode" => Ok(zcode_paths(&home, &|key| std::env::var_os(key)).provider),
        "deepseek-harness" => Ok(super::deepseek_harness::config_path()),
        "glm" => Ok(std::env::var_os("GLM_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".glm"))
            .join("settings.json")),
        _ => Err(invalid()),
    }
}
pub(crate) struct ZCodePaths {
    pub dir: PathBuf,
    pub provider: PathBuf,
}

pub(crate) fn zcode_paths(
    home: &Path,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> ZCodePaths {
    fn absolute(value: &str) -> Option<PathBuf> {
        let path = Path::new(value.trim());
        path.is_absolute().then(|| path.to_owned())
    }

    let isolated = env("CC_SWITCH_TEST_HOME").is_some();
    let env_path = |key: &str| {
        if isolated {
            return None;
        }
        absolute(env(key)?.to_str()?)
    };
    // Desktop bootstraps from the OS home before it redirects the v2 data directory.
    let settings = home.join(".zcode/v2/setting.json");
    let base = super::agent_connections::read(&settings)
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| absolute(value.get("dataBaseDir")?.as_str()?))
        .or_else(|| env_path("ZCODE_DATA_BASE_DIR"))
        .or_else(|| env_path("HOME"))
        .unwrap_or_else(|| home.to_owned());
    let dir = base.join(".zcode/v2");
    let provider = env_path("ZCODE_PERSONAL_PROVIDER_CONFIG_FILE")
        .unwrap_or_else(|| dir.join("provider_config.json"));
    ZCodePaths { dir, provider }
}
pub fn validate(config: &Value) -> Result<(), AppError> {
    let url =
        url::Url::parse(config["baseUrl"].as_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    if !matches!(
        config["protocol"].as_str(),
        Some("openai" | "openai-responses" | "anthropic")
    ) || config["apiKey"]
        .as_str()
        .is_none_or(|key| key.trim().is_empty())
    {
        return Err(invalid());
    }
    let models = config["models"].as_array().ok_or_else(invalid)?;
    let mut seen = std::collections::HashSet::new();
    if models.is_empty()
        || models.iter().any(|m| {
            m["model"]
                .as_str()
                .is_none_or(|id| id.trim().is_empty() || !seen.insert(id))
        })
    {
        return Err(invalid());
    }
    Ok(())
}
fn object(value: &mut Value, key: &str) -> Result<(), AppError> {
    if value.get(key).is_none() {
        value[key] = json!({});
    }
    if !value[key].is_object() {
        return Err(invalid());
    }
    Ok(())
}
pub fn complete_zcode_default_selection(
    value: &mut Value,
    preferred: Option<&str>,
) -> Result<(), AppError> {
    let config = &mut value["config"];
    let selection = &config["defaultModelSelection"];
    let provider = selection["providerId"].clone();
    let model = selection["modelId"].clone();
    let Some(rule) = config
        .pointer_mut("/modelConfigRules/providerModelRules")
        .and_then(Value::as_array_mut)
        .and_then(|rules| {
            rules
                .iter_mut()
                .find(|rule| rule["providerId"] == provider && rule["modelId"] == model)
        })
    else {
        return Ok(());
    };
    let model_config = &mut rule["config"];
    object(model_config, "optionSpecs")?;
    let options = &mut model_config["optionSpecs"];
    object(options, "reasoningLevel")?;
    let values = &mut options["reasoningLevel"]["values"];
    // ZCode validates the saved option against this model's advertised values.
    if values.as_array().is_none_or(Vec::is_empty) {
        *values = json!(["disabled"]);
    }
    let levels = values.as_array().ok_or_else(invalid)?;
    let preferred = preferred.map(|level| if level == "none" { "disabled" } else { level });
    let level = preferred
        .filter(|preferred| levels.iter().any(|level| level == *preferred))
        .or_else(|| levels.iter().rev().find_map(Value::as_str))
        .ok_or_else(invalid)?;
    let level = json!(level);
    let options = &mut config["defaultModelSelection"]["options"];
    if !options.is_object() {
        *options = json!({});
    }
    options["reasoningLevel"] = level;
    Ok(())
}
fn pointer(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| format!("/{}", part.replace('~', "~0").replace('/', "~1")))
        .collect()
}
fn local_url(origin: &str, app: &str, id: &str, upstream: &url::Url) -> Result<String, AppError> {
    let mut url = url::Url::parse(origin).map_err(|_| invalid())?;
    url.set_path(&format!("/agents/{app}/providers/{id}{}", upstream.path()));
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.into())
}

pub struct Document {
    pub value: Value,
    toml: Option<toml_edit::DocumentMut>,
    original: Value,
    source: String,
    existed: bool,
    cordis: bool,
    jsonc: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    pub id: String,
    pub pointer: String,
    pub upstream: String,
    pub local: String,
    pub models: Vec<String>,
    pub provider_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_provider: Option<Value>,
}
impl Document {
    pub fn parse(app: &str, text: &str) -> Result<Self, AppError> {
        if !supported(app) {
            return Err(invalid());
        }
        let (value, toml) = if app == "deepseek-harness" {
            (
                super::deepseek_harness::parse(text).map_err(|_| invalid())?,
                None,
            )
        } else if app == "kimi" {
            let doc = text
                .parse::<toml_edit::DocumentMut>()
                .map_err(|_| invalid())?;
            let value = text.parse::<toml::Value>().map_err(|_| invalid())?;
            (
                serde_json::to_value(value).map_err(|_| invalid())?,
                Some(doc),
            )
        } else if app == "qwen" {
            (
                super::agent_connections::jsonc::parse(text).map_err(|_| invalid())?,
                None,
            )
        } else {
            (
                serde_json::from_str::<Value>(text).map_err(|_| invalid())?,
                None,
            )
        };
        if !value.is_object() {
            return Err(invalid());
        }
        Ok(Self {
            original: value.clone(),
            value,
            toml,
            source: text.into(),
            existed: true,
            cordis: app == "deepseek-harness",
            jsonc: app == "qwen",
        })
    }
    pub fn read(app: &str, path: &Path) -> Result<Self, AppError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(app, &text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut doc = Self::parse(
                    app,
                    if app == "kimi" {
                        ""
                    } else if app == "deepseek-harness" {
                        "[]"
                    } else {
                        "{}"
                    },
                )?;
                doc.existed = false;
                Ok(doc)
            }
            Err(_) => Err(invalid()),
        }
    }
    pub fn encode(&self) -> Result<String, AppError> {
        if self.cordis {
            return super::deepseek_harness::encode(&self.source, &self.value)
                .map_err(|_| invalid());
        }
        if self.jsonc {
            return super::agent_connections::jsonc::encode(
                &self.source,
                &self.original,
                &self.value,
            )
            .map_err(|_| invalid());
        }
        if let Some(mut toml) = self.toml.clone() {
            patch_toml(toml.as_item_mut(), &self.original, &self.value)?;
            Ok(toml.to_string())
        } else {
            serde_json::to_string_pretty(&self.value).map_err(|_| invalid())
        }
    }
    pub fn write(&self, path: &Path) -> Result<(), AppError> {
        let live = std::fs::read_to_string(path);
        if live.is_ok() != self.existed {
            return Err(invalid());
        }
        if live.as_deref().is_ok_and(|text| text != self.source) {
            return Err(invalid());
        }
        if live
            .as_ref()
            .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        {
            return Err(invalid());
        }
        atomic_write_private(path, self.encode()?.as_bytes())
    }
    pub fn selection(&self, app: &str) -> Value {
        match app {
            "deepseek-harness" => super::deepseek_harness::selection(&self.value),
            "kimi" => self.value["default_model"].clone(),
            "qwen" => {
                json!({"model":self.value["model"]["name"],"baseUrl":self.value["model"]["baseUrl"],"auth":self.value["security"]["auth"]["selectedType"]})
            }
            "zcode" => self.value["config"]["defaultModelSelection"].clone(),
            _ => Value::Null,
        }
    }
    pub fn selection_owned(&self, app: &str, id: Option<&str>) -> bool {
        let prefix = id
            .map(|id| format!("varyai-{id}"))
            .unwrap_or_else(|| "varyai-".into());
        match app {
            "deepseek-harness" => {
                self.selection(app)["provider"]
                    .as_str()
                    .is_some_and(|provider| {
                        if id.is_some() {
                            provider == prefix
                        } else {
                            provider.starts_with(&prefix)
                        }
                    })
            }
            "kimi" => self.value["default_model"].as_str().is_some_and(|s| {
                s.starts_with(&format!("{prefix}{}", if id.is_some() { "-" } else { "" }))
                    || ((id.is_none() || id == Some("shared-catalog"))
                        && self.value["models"][s]["provider"] == "Vary AI"
                        && self.value["providers"]["Vary AI"]["base_url"]
                            .as_str()
                            .and_then(|url| url::Url::parse(url).ok())
                            .is_some_and(|url| {
                                url.host_str() == Some("127.0.0.1")
                                    && url.path().starts_with("/connections/kimi/")
                            }))
            }),
            "zcode" => self.value["config"]["defaultModelSelection"]["providerId"]
                .as_str()
                .is_some_and(|s| {
                    if id.is_some() {
                        s == prefix
                    } else {
                        s.starts_with(&prefix)
                    }
                }),
            "qwen" => {
                let v1_owned = self.value["model"]["name"]
                    .as_str()
                    .and_then(|name| name.split_once('/'))
                    .is_some_and(|(provider, model_id)| {
                        let provider_matches = match id {
                            Some(id) => provider == qwen_v1_provider_key(id),
                            None => provider == "varyai" || provider.starts_with("varyai-"),
                        };
                        provider_matches
                            && self.value["providers"].get(provider).is_some_and(|entry| {
                                entry["model"].as_str() == Some(model_id)
                                    || entry["models"].as_array().is_some_and(|models| {
                                        models
                                            .iter()
                                            .any(|row| row["model"].as_str() == Some(model_id))
                                    })
                            })
                    });
                v1_owned
                    || self.value["modelProviders"]
                        .as_object()
                        .is_some_and(|groups| {
                            groups.iter().any(|(protocol, models)| {
                                models.as_array().is_some_and(|models| {
                                    models.iter().any(|model| {
                                        self.qwen_selection_matches(
                                            protocol,
                                            model,
                                            &self.selection("qwen"),
                                        ) && model["envKey"].as_str().is_some_and(|env| {
                                            id.map(|id| {
                                                env == format!(
                                                    "VARYAI_{}_API_KEY",
                                                    id.replace('-', "_")
                                                )
                                            })
                                            .unwrap_or_else(|| env.starts_with("VARYAI_"))
                                        })
                                    })
                                })
                            })
                        })
            }
            _ => false,
        }
    }
    pub fn set_selection(&mut self, app: &str, selection: &Value) -> Result<(), AppError> {
        if app == "deepseek-harness" {
            return super::deepseek_harness::set_selection(&mut self.value, selection)
                .map_err(|_| invalid());
        }
        fn set(value: &mut Value, key: &str, selection: &Value) -> Result<(), AppError> {
            let map = value.as_object_mut().ok_or_else(invalid)?;
            if selection.is_null() {
                map.remove(key);
            } else {
                map.insert(key.into(), selection.clone());
            }
            Ok(())
        }
        match app {
            "kimi" => set(&mut self.value, "default_model", selection),
            "qwen" => {
                object(&mut self.value, "model")?;
                object(&mut self.value, "security")?;
                object(&mut self.value["security"], "auth")?;
                set(&mut self.value["model"], "name", &selection["model"])?;
                set(&mut self.value["model"], "baseUrl", &selection["baseUrl"])?;
                set(
                    &mut self.value["security"]["auth"],
                    "selectedType",
                    &selection["auth"],
                )
            }
            "zcode" => {
                object(&mut self.value, "config")?;
                set(
                    &mut self.value["config"],
                    "defaultModelSelection",
                    selection,
                )
            }
            _ => Err(invalid()),
        }
    }
    pub fn selection_available(&self, app: &str, selection: &Value) -> bool {
        match app {
            "deepseek-harness" => self.value["providers"]
                .as_object()
                .is_some_and(|providers| {
                    providers.values().any(|entry| {
                        selection["provider"]
                            .as_str()
                            .and_then(|provider| entry["config"]["providers"].get(provider))
                            .and_then(|provider| provider["models"].as_array())
                            .is_some_and(|models| {
                                models.iter().any(|model| model["id"] == selection["model"])
                            })
                    })
                }),
            "kimi" => selection
                .as_str()
                .is_some_and(|id| self.value["models"].get(id).is_some()),
            "qwen" => {
                let v1_available = selection["model"]
                    .as_str()
                    .and_then(|name| name.split_once('/'))
                    .is_some_and(|(provider, model_id)| {
                        self.value["providers"].get(provider).is_some_and(|entry| {
                            entry["model"].as_str() == Some(model_id)
                                || entry["models"].as_array().is_some_and(|models| {
                                    models
                                        .iter()
                                        .any(|row| row["model"].as_str() == Some(model_id))
                                })
                        })
                    });
                v1_available
                    || self.value["modelProviders"]
                        .as_object()
                        .is_some_and(|groups| {
                            groups.iter().any(|(protocol, models)| {
                                models.as_array().is_some_and(|models| {
                                    models.iter().any(|model| {
                                        self.qwen_selection_matches(protocol, model, selection)
                                    })
                                })
                            })
                        })
            }
            "zcode" => self
                .value
                .pointer("/config/providerConfigRules/providerRules")
                .and_then(Value::as_array)
                .is_some_and(|rules| {
                    rules.iter().any(|rule| {
                        rule["providerId"] == selection["providerId"]
                            && rule["config"]["personalModelIds"]
                                .as_array()
                                .is_some_and(|models| models.contains(&selection["modelId"]))
                    })
                }),
            _ => false,
        }
    }
    pub fn qwen_model_protocol<'a>(&'a self, provider: &'a str, model: &Value) -> &'a str {
        let protocol = self.value["providerProtocol"][provider]
            .as_str()
            .unwrap_or(provider);
        if protocol == "openai" && model["wireApi"] == "responses" {
            "openai-responses"
        } else {
            protocol
        }
    }
    fn qwen_selection_matches(&self, provider: &str, model: &Value, selection: &Value) -> bool {
        selection["auth"] == self.qwen_model_protocol(provider, model)
            && model["id"] == selection["model"]
            && (selection["baseUrl"].is_null() || model["baseUrl"] == selection["baseUrl"])
    }

    pub fn clear_managed_models(&mut self, app: &str) -> Result<(), AppError> {
        if app == "deepseek-harness" {
            self.value["legacyProviders"] = json!(false);
            self.value["providers"]
                .as_object_mut()
                .ok_or_else(invalid)?
                .clear();
            super::deepseek_harness::set_selection(&mut self.value, &Value::Null)
                .map_err(|_| invalid())?;
            return Ok(());
        }
        if self.value.as_object().is_some_and(|value| value.is_empty()) {
            return Ok(());
        }
        match app {
            "kimi" => {
                object(&mut self.value, "providers")?;
                object(&mut self.value, "models")?;
                let models = self.value["models"].as_object().ok_or_else(invalid)?;
                let owned: std::collections::HashSet<_> = models
                    .iter()
                    .filter(|(alias, model)| {
                        model["model"].as_str().is_some_and(|wire| {
                            alias.strip_prefix("varyai-").is_some_and(|suffix| {
                                suffix
                                    .strip_suffix(&format!("-{wire}"))
                                    .is_some_and(|id| !id.is_empty())
                            })
                        })
                    })
                    .map(|(alias, _)| alias.clone())
                    .collect();
                let providers: Vec<_> = self.value["providers"]
                    .as_object()
                    .ok_or_else(invalid)?
                    .iter()
                    .filter(|(name, provider)| {
                        let references: Vec<_> = models
                            .iter()
                            .filter(|(_, m)| m["provider"] == **name)
                            .collect();
                        provider.get("oauth").is_none()
                            && provider["type"] != "kimi"
                            && (!references.is_empty() || name.starts_with("varyai-"))
                            && references.iter().all(|(alias, _)| owned.contains(*alias))
                    })
                    .map(|(name, _)| name.clone())
                    .collect();
                self.value["models"]
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .retain(|alias, _| !owned.contains(alias));
                self.value["providers"]
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .retain(|name, _| !providers.contains(name));
            }
            "qwen" => {
                if let Some(providers) = self
                    .value
                    .get_mut("providers")
                    .and_then(Value::as_object_mut)
                {
                    providers.retain(|key, _| key != "varyai" && !key.starts_with("varyai-"));
                }
                let managed = |key: &str| key.starts_with("VARYAI_") && key.ends_with("_API_KEY");
                if let Some(groups) = self
                    .value
                    .get_mut("modelProviders")
                    .and_then(Value::as_object_mut)
                {
                    for models in groups.values_mut() {
                        models
                            .as_array_mut()
                            .ok_or_else(invalid)?
                            .retain(|model| !model["envKey"].as_str().is_some_and(managed));
                    }
                }
                if let Some(env) = self.value.get_mut("env").and_then(Value::as_object_mut) {
                    env.retain(|key, _| !managed(key));
                }
            }
            "zcode" => {
                self.ensure_zcode_config()?;
                for path in [
                    "/config/providerConfigRules/providerRules",
                    "/config/modelConfigRules/providerModelRules",
                    "/config/modelConfigRules/manualProviderModelRules",
                ] {
                    if let Some(rules) = self.value.pointer_mut(path).and_then(Value::as_array_mut)
                    {
                        rules.retain(|rule| {
                            !rule["providerId"]
                                .as_str()
                                .is_some_and(|id| id.starts_with("varyai-"))
                        });
                    }
                }
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }

    fn rename_kimi_provider(&mut self, previous_key: &str, name: &str) -> Result<(), AppError> {
        let provider_name = name.trim();
        if provider_name.is_empty()
            || (provider_name != previous_key
                && self.value["providers"].get(provider_name).is_some())
        {
            return Err(invalid());
        }
        if previous_key != provider_name {
            if let Some(previous) = self.value["providers"]
                .as_object_mut()
                .ok_or_else(invalid)?
                .remove(previous_key)
            {
                self.value["providers"][provider_name] = previous;
            }
            for model in self.value["models"]
                .as_object_mut()
                .ok_or_else(invalid)?
                .values_mut()
            {
                if model["provider"] == previous_key {
                    model["provider"] = json!(provider_name);
                }
            }
        }
        Ok(())
    }

    pub fn apply(
        &mut self,
        app: &str,
        id: &str,
        name: &str,
        config: &Value,
    ) -> Result<(), AppError> {
        validate(config)?;
        if app == "deepseek-harness" {
            return super::deepseek_harness::apply(&mut self.value, id, name, config)
                .map_err(|_| invalid());
        }
        let key = format!("varyai-{id}");
        let models = config["models"].as_array().ok_or_else(invalid)?;
        let first = models
            .first()
            .and_then(|m| m["model"].as_str())
            .ok_or_else(invalid)?;
        match app {
            "kimi" => {
                object(&mut self.value, "providers")?;
                object(&mut self.value, "models")?;
                let previous_key = if id == "shared-catalog"
                    && self.value["providers"].get(name.trim()).is_some()
                {
                    name.trim().to_owned()
                } else {
                    self.kimi_provider_key(id)
                };
                self.rename_kimi_provider(&previous_key, name)?;
                let provider_name = name.trim();
                let protocol = match config["protocol"].as_str() {
                    Some("anthropic") => "anthropic",
                    Some("openai-responses") => "openai_responses",
                    _ if id == "shared-catalog" => "kimi",
                    _ => "openai",
                };
                object(&mut self.value["providers"], provider_name)?;
                self.value["providers"][provider_name]["type"] = json!(protocol);
                self.value["providers"][provider_name]["base_url"] = config["baseUrl"].clone();
                self.value["providers"][provider_name]["api_key"] = config["apiKey"].clone();
                self.value["models"]
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .retain(|_, existing| {
                        existing["provider"] != provider_name
                            || models
                                .iter()
                                .any(|model| model["model"] == existing["model"])
                    });
                for model in models {
                    let wire = model["model"].as_str().ok_or_else(invalid)?;
                    let alias = if id == "shared-catalog" {
                        wire.to_owned()
                    } else {
                        format!("{key}-{wire}")
                    };
                    if id != "shared-catalog"
                        && self.value["models"]
                            .get(&alias)
                            .is_some_and(|entry| entry["provider"] != provider_name)
                    {
                        return Err(invalid());
                    }
                    object(&mut self.value["models"], &alias)?;
                    let entry = &mut self.value["models"][&alias];
                    entry["provider"] = json!(provider_name);
                    entry["model"] = json!(wire);
                    entry["display_name"] = model
                        .get("displayName")
                        .cloned()
                        .unwrap_or_else(|| json!(wire));
                    if model["contextWindow"].is_u64() || entry.get("max_context_size").is_none() {
                        entry["max_context_size"] =
                            json!(model["contextWindow"].as_u64().unwrap_or(200000));
                    }
                }
                self.value["default_model"] = json!(if id == "shared-catalog" {
                    first.to_owned()
                } else {
                    format!("{key}-{first}")
                });
            }
            "qwen" => {
                let env = format!("VARYAI_{}_API_KEY", id.replace('-', "_"));
                let v1_key = qwen_v1_provider_key(id);
                if qwen_uses_v1(&self.value) {
                    for section in ["providers", "model", "security"] {
                        object(&mut self.value, section)?;
                    }
                    object(&mut self.value["security"], "auth")?;
                    let protocol = match config["protocol"].as_str() {
                        Some("anthropic") => "anthropic",
                        Some("openai-responses") => "openai-responses",
                        _ => "openai",
                    };
                    let v1_models = models
                        .iter()
                        .map(|m| {
                            let mut row = json!({
                                "model": m["model"],
                                "displayName": m.get("displayName").unwrap_or(&m["model"]),
                            });
                            if let Some(window) =
                                m["contextWindow"].as_u64().filter(|window| *window > 0)
                            {
                                row["contextWindow"] = json!(window);
                            }
                            if let Some(output) =
                                m["maxOutputTokens"].as_u64().filter(|tokens| *tokens > 0)
                            {
                                row["maxOutputTokens"] = json!(output);
                            }
                            row
                        })
                        .collect::<Vec<_>>();
                    let provider_entry = json!({
                        "type": "openai-compatible",
                        "protocol": protocol,
                        "authType": "bearer",
                        "displayName": name,
                        "baseUrl": config["baseUrl"],
                        "apiKey": config["apiKey"],
                        "model": first,
                        "models": v1_models,
                    });
                    crate::qoder_config::validate_provider(&provider_entry)
                        .map_err(|_| invalid())?;
                    self.value["providers"][&v1_key] = provider_entry;
                    self.value["model"]["name"] = json!(format!("{v1_key}/{first}"));
                    self.value["security"]["auth"]["selectedType"] = json!(protocol);
                    // Clean up legacy v0 Vary AI projection entries when upgrading to v1.
                    if let Some(groups) = self
                        .value
                        .get_mut("modelProviders")
                        .and_then(Value::as_object_mut)
                    {
                        for entries in groups.values_mut() {
                            if let Some(entries) = entries.as_array_mut() {
                                entries.retain(|model| model["envKey"] != env);
                            }
                        }
                        groups.retain(|_, entries| {
                            entries.as_array().is_none_or(|items| !items.is_empty())
                        });
                    }
                    if self
                        .value
                        .get("modelProviders")
                        .and_then(Value::as_object)
                        .is_some_and(serde_json::Map::is_empty)
                    {
                        if let Some(root) = self.value.as_object_mut() {
                            root.remove("modelProviders");
                        }
                    }
                    if let Some(env_map) = self.value.get_mut("env").and_then(Value::as_object_mut)
                    {
                        env_map.remove(&env);
                    }
                    if self
                        .value
                        .get("env")
                        .and_then(Value::as_object)
                        .is_some_and(serde_json::Map::is_empty)
                    {
                        if let Some(root) = self.value.as_object_mut() {
                            root.remove("env");
                        }
                    }
                    if self.value["model"]["baseUrl"].as_str().is_some_and(|url| {
                        url.contains("/connections/qwen")
                            || url == config["baseUrl"].as_str().unwrap_or_default()
                    }) {
                        if let Some(model) = self.value["model"].as_object_mut() {
                            model.remove("baseUrl");
                        }
                    }
                } else {
                    for section in ["modelProviders", "env", "model", "security"] {
                        object(&mut self.value, section)?;
                    }
                    object(&mut self.value["security"], "auth")?;
                    if let Some(providers) = self
                        .value
                        .get_mut("providers")
                        .and_then(Value::as_object_mut)
                    {
                        providers.remove(&v1_key);
                    }
                    if self
                        .value
                        .get("providers")
                        .and_then(Value::as_object)
                        .is_some_and(serde_json::Map::is_empty)
                    {
                        if let Some(root) = self.value.as_object_mut() {
                            root.remove("providers");
                        }
                    }
                    self.value["env"][&env] = config["apiKey"].clone();
                    for entries in self.value["modelProviders"]
                        .as_object_mut()
                        .ok_or_else(invalid)?
                        .values_mut()
                    {
                        if let Some(entries) = entries.as_array_mut() {
                            entries.retain(|model| model["envKey"] != env);
                        }
                    }
                    let protocol = if config["protocol"] == "anthropic" {
                        "anthropic"
                    } else {
                        "openai"
                    };
                    let mut entries = self.value["modelProviders"]
                        .get(protocol)
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    entries.retain(|model| model["envKey"] != env);
                    if entries.iter().any(|existing| {
                        let responses = config["protocol"] == "openai-responses";
                        models.iter().any(|model| model["model"] == existing["id"])
                            && existing["baseUrl"] == config["baseUrl"]
                            && (existing["wireApi"] == "responses") == responses
                    }) {
                        return Err(AppError::localized(
                            "agents.duplicate_model",
                            "该 API 协议和接口地址已有相同模型 ID，请编辑已有配置",
                            "This API protocol and endpoint already have that model ID; edit the existing configuration",
                        ));
                    }
                    entries.extend(models.iter().map(|m| {
                        let mut model = json!({"id":m["model"],"name":m.get("displayName").unwrap_or(&m["model"]),"baseUrl":config["baseUrl"],"envKey":env});
                        if config["protocol"] == "openai-responses" { model["wireApi"] = json!("responses"); }
                        if let Some(window) = m["contextWindow"].as_u64().filter(|window|*window>0) {
                            model["generationConfig"] = json!({"contextWindowSize":window});
                        }
                        model
                    }));
                    self.value["modelProviders"][protocol] = Value::Array(entries);
                    self.value["model"]["name"] = json!(first);
                    self.value["model"]["baseUrl"] = config["baseUrl"].clone();
                    self.value["security"]["auth"]["selectedType"] =
                        if config["protocol"] == "openai-responses" {
                            json!("openai-responses")
                        } else {
                            json!(protocol)
                        };
                }
            }
            "zcode" => {
                self.ensure_zcode_config()?;
                let protocol = match config["protocol"].as_str() {
                    Some("anthropic") => "anthropic-messages",
                    Some("openai-responses") => "openai-responses",
                    _ => "openai-chat-completions",
                };
                let ids: Vec<_> = models.iter().map(|m| m["model"].clone()).collect();
                let rules = self
                    .value
                    .pointer_mut("/config/providerConfigRules/providerRules")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(invalid)?;
                let existing = rules.iter().position(|r| r["providerId"] == key);
                let mut rule = existing
                    .map(|i| rules[i].clone())
                    .unwrap_or_else(|| json!({"providerId":key,"config":{}}));
                rule["providerName"] = json!(name);
                if rule["enabled"] == false {
                    rule["enabled"] = json!(true);
                }
                object(&mut rule, "config")?;
                if rule["config"]["visibility"] == "hidden" {
                    rule["config"]["visibility"] = json!("visible");
                }
                rule["config"]["group"] = json!("standard-personal");
                rule["config"]["access"] = json!({"type":"api-key","apiKey":config["apiKey"]});
                rule["config"]["api"] = json!({"type":protocol,"baseUrl":config["baseUrl"]});
                rule["config"]["personalModelIds"] = json!(ids);
                rule["config"]["modelOrder"] = json!(ids);
                if let Some(index) = existing {
                    rules[index] = rule;
                } else {
                    rules.push(rule);
                }
                // ZCode rejects the entire catalog if a model appears in both rule sets.
                let model_rules = &mut self.value["config"]["modelConfigRules"];
                if model_rules.get("manualProviderModelRules").is_none() {
                    model_rules["manualProviderModelRules"] = json!([]);
                }
                model_rules["manualProviderModelRules"]
                    .as_array_mut()
                    .ok_or_else(invalid)?
                    .retain(|rule| rule["providerId"] != key || !ids.contains(&rule["modelId"]));
                let rules = self
                    .value
                    .pointer_mut("/config/modelConfigRules/providerModelRules")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(invalid)?;
                let previous: Vec<_> = rules
                    .iter()
                    .filter(|r| r["providerId"] == key)
                    .cloned()
                    .collect();
                rules.retain(|r| r["providerId"] != key);
                for model in models {
                    let mut rule = previous
                        .iter()
                        .find(|r| r["modelId"] == model["model"])
                        .cloned()
                        .unwrap_or_else(
                            || json!({"providerId":key,"modelId":model["model"],"config":{}}),
                        );
                    object(&mut rule["config"], "properties")?;
                    rule["config"]["enabled"] = json!(true);
                    if model["contextWindow"].is_u64()
                        || rule["config"]["properties"].get("contextWindow").is_none()
                    {
                        rule["config"]["properties"]["contextWindow"] =
                            json!(model["contextWindow"].as_u64().unwrap_or(200000));
                    }
                    rules.push(rule);
                }
                self.value["config"]["defaultModelSelection"] =
                    json!({"providerId":key,"modelId":first});
                complete_zcode_default_selection(&mut self.value, None)?;
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
    fn ensure_zcode_config(&mut self) -> Result<(), AppError> {
        if self.value.as_object().is_some_and(|v| v.is_empty()) {
            self.value = json!({"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}});
        }
        if !self
            .value
            .pointer("/config/providerConfigRules/providerRules")
            .is_some_and(Value::is_array)
            || !self
                .value
                .pointer("/config/modelConfigRules/providerModelRules")
                .is_some_and(Value::is_array)
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn prepare_zcode_official(&mut self, builtin: &Value) -> Result<Vec<Value>, AppError> {
        self.ensure_zcode_config()?;
        let defaults = builtin
            .pointer("/config/providerConfigRules/providerRules")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?;
        let rules = self
            .value
            .pointer_mut("/config/providerConfigRules/providerRules")
            .and_then(Value::as_array_mut)
            .ok_or_else(invalid)?;
        let mut added = Vec::new();
        for default in defaults.iter().filter(|r| {
            r["providerId"]
                .as_str()
                .is_some_and(|id| id.starts_with("account:"))
        }) {
            let Some(api) = default
                .pointer("/config/api")
                .filter(|api| api["baseUrl"].is_string())
            else {
                continue;
            };
            if let Some(rule) = rules
                .iter_mut()
                .find(|r| r["providerId"] == default["providerId"])
            {
                object(&mut rule["config"], "api")?;
                if rule["config"]["api"].get("baseUrl").is_none() {
                    return Err(invalid());
                }
            } else {
                let rule = json!({"providerId":default["providerId"],"config":{"api":api}});
                rules.push(rule.clone());
                added.push(rule);
            }
        }
        Ok(added)
    }
    pub fn route(&mut self, app: &str, origin: &str) -> Result<Vec<Route>, AppError> {
        let mut candidates: Vec<(String, String, Vec<String>)> = Vec::new();
        if app == "deepseek-harness" {
            candidates = super::deepseek_harness::candidates(&self.value);
        } else if app == "kimi" {
            if let Some(providers) = self.value["providers"].as_object() {
                for (id, p) in providers {
                    if !matches!(
                        p["type"].as_str(),
                        Some(
                            "kimi" | "openai" | "openai_legacy" | "openai_responses" | "anthropic"
                        )
                    ) {
                        return Err(invalid());
                    }
                    if let Some(base) = p["base_url"].as_str() {
                        let models = self.value["models"]
                            .as_object()
                            .into_iter()
                            .flat_map(|ms| ms.values())
                            .filter(|m| m["provider"] == *id && m.get("base_url").is_none())
                            .filter_map(|m| m["model"].as_str().map(String::from))
                            .collect();
                        candidates.push((
                            pointer(&["providers", id, "base_url"]),
                            base.into(),
                            models,
                        ));
                    }
                }
            }
            if let Some(models) = self.value["models"].as_object() {
                for (alias, model) in models {
                    if let (Some(base), Some(wire)) =
                        (model["base_url"].as_str(), model["model"].as_str())
                    {
                        candidates.push((
                            pointer(&["models", alias, "base_url"]),
                            base.into(),
                            vec![wire.into()],
                        ));
                    }
                }
            }
        } else if app == "qwen" {
            if let Some(providers) = self.value["providers"].as_object() {
                for (provider_key, entry) in providers {
                    let Some(base) = entry["baseUrl"].as_str() else {
                        continue;
                    };
                    let protocol = entry["protocol"].as_str().unwrap_or("openai");
                    if !matches!(protocol, "openai" | "openai-responses" | "anthropic") {
                        return Err(invalid());
                    }
                    let mut models = entry["models"]
                        .as_array()
                        .map(|rows| {
                            rows.iter()
                                .filter_map(|row| row["model"].as_str().map(String::from))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if let Some(default_model) = entry["model"].as_str() {
                        if !models.iter().any(|model| model == default_model) {
                            models.push(default_model.to_owned());
                        }
                    }
                    candidates.push((
                        pointer(&["providers", provider_key, "baseUrl"]),
                        base.into(),
                        models,
                    ));
                }
            }
            if let Some(providers) = self.value["modelProviders"].as_object() {
                for (protocol, models) in providers {
                    let kind = self.value["providerProtocol"][protocol]
                        .as_str()
                        .unwrap_or(protocol);
                    if !matches!(kind, "openai" | "anthropic") {
                        return Err(invalid());
                    }
                    for (index, m) in models.as_array().ok_or_else(invalid)?.iter().enumerate() {
                        if let (Some(base), Some(model)) = (m["baseUrl"].as_str(), m["id"].as_str())
                        {
                            candidates.push((
                                pointer(&[
                                    "modelProviders",
                                    protocol,
                                    &index.to_string(),
                                    "baseUrl",
                                ]),
                                base.into(),
                                vec![model.into()],
                            ));
                        }
                    }
                }
            }
        } else if app == "zcode" {
            self.ensure_zcode_config()?;
            let rules = self
                .value
                .pointer("/config/providerConfigRules/providerRules")
                .and_then(Value::as_array)
                .ok_or_else(invalid)?;
            for (index, rule) in rules.iter().enumerate() {
                if rule["enabled"] == false {
                    continue;
                }
                if let Some(base) = rule.pointer("/config/api/baseUrl").and_then(Value::as_str) {
                    if !matches!(
                        rule.pointer("/config/api/type").and_then(Value::as_str),
                        Some("anthropic-messages" | "openai-chat-completions" | "openai-responses")
                    ) {
                        return Err(invalid());
                    }
                    let models = rule["config"]["personalModelIds"]
                        .as_array()
                        .map(|ms| {
                            ms.iter()
                                .filter_map(Value::as_str)
                                .map(String::from)
                                .collect()
                        })
                        .unwrap_or_default();
                    candidates.push((
                        pointer(&[
                            "config",
                            "providerConfigRules",
                            "providerRules",
                            &index.to_string(),
                            "config",
                            "api",
                            "baseUrl",
                        ]),
                        base.into(),
                        models,
                    ));
                }
            }
        } else {
            return Err(invalid());
        }
        let mut routes = Vec::new();
        for (path, upstream, models) in candidates {
            let url = url::Url::parse(&upstream).map_err(|_| invalid())?;
            if !matches!(url.scheme(), "https" | "http")
                || url.query().is_some()
                || url.fragment().is_some()
                || url.password().is_some()
                || !url.username().is_empty()
                || upstream.contains("/agents/")
            {
                return Err(invalid());
            }
            let qwen_v1_provider = if app == "qwen" && path.starts_with("/providers/") {
                path.split('/').nth(2)
            } else {
                None
            };
            let qwen_model = if app == "qwen" && qwen_v1_provider.is_none() {
                path.rsplit_once('/')
                    .and_then(|(parent, _)| self.value.pointer(parent))
            } else {
                None
            };
            let qwen_protocol = path.split('/').nth(2).unwrap_or_default();
            let qwen_selected = self.value["model"]["baseUrl"].is_string()
                && qwen_model.is_some_and(|model| {
                    self.qwen_selection_matches(qwen_protocol, model, &self.selection("qwen"))
                });
            let identity = if let Some(provider_key) = qwen_v1_provider {
                format!("qwen-v1:{provider_key}:{upstream}")
            } else if let Some(model) = qwen_model {
                format!(
                    "qwen:{qwen_protocol}:{}:{}:{}:{upstream}",
                    model["envKey"].as_str().unwrap_or_default(),
                    model["id"].as_str().unwrap_or_default(),
                    model["wireApi"].as_str().unwrap_or("chat")
                )
            } else if app == "zcode" {
                let provider = path
                    .strip_suffix("/config/api/baseUrl")
                    .and_then(|p| self.value.pointer(p))
                    .and_then(|rule| rule["providerId"].as_str())
                    .ok_or_else(invalid)?;
                format!("zcode:{provider}:{upstream}")
            } else {
                path.clone()
            };
            let id = format!("{:x}", sha2::Sha256::digest(identity.as_bytes()));
            let local = local_url(origin, app, &id, &url)?;
            let provider_id = if let Some(provider_key) = qwen_v1_provider {
                if provider_key == "varyai" {
                    Some("shared-catalog".to_owned())
                } else {
                    provider_key.strip_prefix("varyai-").map(String::from)
                }
            } else if app == "qwen" {
                path.rsplit_once('/')
                    .and_then(|(model_path, _)| self.value.pointer(model_path))
                    .and_then(|model| model["envKey"].as_str())
                    .and_then(|env| env.strip_prefix("VARYAI_")?.strip_suffix("_API_KEY"))
                    .map(|id| id.replace('_', "-"))
            } else if app == "zcode" {
                path.split('/')
                    .nth(4)
                    .and_then(|index| index.parse::<usize>().ok())
                    .and_then(|index| {
                        self.value
                            .pointer("/config/providerConfigRules/providerRules")?
                            .get(index)
                    })
                    .and_then(|rule| rule["providerId"].as_str())
                    .and_then(|id| id.strip_prefix("varyai-"))
                    .map(String::from)
            } else if app == "deepseek-harness" {
                path.rsplit('/')
                    .find_map(|part| part.strip_prefix("varyai-"))
                    .map(String::from)
            } else if app == "kimi" {
                self.value["models"].as_object().and_then(|models| {
                    models.iter().find_map(|(alias, model)| {
                        let provider = model["provider"].as_str()?;
                        if path != pointer(&["providers", provider, "base_url"])
                            && path != pointer(&["models", alias, "base_url"])
                        {
                            return None;
                        }
                        alias
                            .strip_prefix("varyai-")?
                            .strip_suffix(&format!("-{}", model["model"].as_str()?))
                            .map(String::from)
                    })
                })
            } else {
                path.split('/')
                    .find_map(|part| part.strip_prefix("varyai-"))
                    .map(String::from)
            }
            .unwrap_or_else(|| format!("native-{id}"));
            let slot = self.value.pointer_mut(&path).ok_or_else(invalid)?;
            *slot = json!(local);
            if qwen_selected {
                self.value["model"]["baseUrl"] = json!(local);
            }
            routes.push(Route {
                provider_id,
                created_provider: None,
                id,
                pointer: path,
                upstream,
                local,
                models,
            });
        }
        if routes.is_empty() {
            return Err(AppError::localized(
                "agents.no_models",
                "请先在客户端登录或应用一个 API Key 模型配置",
                "Sign in in the client or apply an API-key model configuration first",
            ));
        }
        Ok(routes)
    }
    pub fn restore(&mut self, routes: &[Route]) -> Result<(), AppError> {
        fn restore_owned(value: &mut Value, routes: &[Route]) {
            match value {
                Value::String(text) => {
                    if let Some(route) = routes.iter().find(|route| route.local == *text) {
                        *text = route.upstream.clone();
                    }
                }
                Value::Array(values) => {
                    for value in values {
                        restore_owned(value, routes);
                    }
                }
                Value::Object(values) => {
                    for value in values.values_mut() {
                        restore_owned(value, routes);
                    }
                }
                _ => {}
            }
        }
        restore_owned(&mut self.value, routes);
        if let Some(rules) = self
            .value
            .pointer_mut("/config/providerConfigRules/providerRules")
            .and_then(Value::as_array_mut)
        {
            rules.retain(|rule| {
                !routes
                    .iter()
                    .any(|route| route.created_provider.as_ref() == Some(rule))
            });
        }
        Ok(())
    }
    fn kimi_provider_key(&self, id: &str) -> String {
        self.value["models"]
            .as_object()
            .and_then(|models| {
                models.iter().find_map(|(alias, model)| {
                    let wire = model["model"].as_str()?;
                    (alias == &format!("varyai-{id}-{wire}")
                        || (id == "shared-catalog"
                            && alias == wire
                            && model["provider"] == "Vary AI"))
                        .then(|| model["provider"].as_str().map(String::from))?
                })
            })
            .unwrap_or_else(|| format!("varyai-{id}"))
    }

    pub fn remove(&mut self, app: &str, id: &str, expected: &Value) -> Result<(), AppError> {
        if app == "deepseek-harness" {
            return super::deepseek_harness::remove(&mut self.value, id, expected)
                .map_err(|_| invalid());
        }
        let key = if app == "kimi" {
            self.kimi_provider_key(id)
        } else {
            format!("varyai-{id}")
        };
        if app == "qwen" {
            let v1_key = qwen_v1_provider_key(id);
            if let Some(entry) = self.value.get("providers").and_then(|p| p.get(&v1_key)) {
                if entry.get("baseUrl") != expected.get("baseUrl")
                    || entry.get("apiKey") != expected.get("apiKey")
                {
                    return Err(invalid());
                }
                if let Some(providers) = self
                    .value
                    .get_mut("providers")
                    .and_then(Value::as_object_mut)
                {
                    providers.remove(&v1_key);
                }
            }
            let env_key = format!("VARYAI_{}_API_KEY", id.replace('-', "_"));
            if self.value["env"]
                .get(&env_key)
                .is_some_and(|key| Some(key) != expected.get("apiKey"))
            {
                return Err(invalid());
            }
            if let Some(groups) = self.value["modelProviders"].as_object() {
                for models in groups.values().filter_map(Value::as_array) {
                    if models.iter().any(|m| {
                        m["envKey"] == env_key && m.get("baseUrl") != expected.get("baseUrl")
                    }) {
                        return Err(invalid());
                    }
                }
            }
            if let Some(groups) = self.value["modelProviders"].as_object_mut() {
                for models in groups.values_mut().filter_map(Value::as_array_mut) {
                    models.retain(|m| m["envKey"] != env_key);
                }
            }
            if let Some(env) = self.value["env"].as_object_mut() {
                env.remove(&env_key);
            }
            return Ok(());
        }
        if app == "zcode" {
            self.ensure_zcode_config()?;
            let rules = self
                .value
                .pointer_mut("/config/providerConfigRules/providerRules")
                .and_then(Value::as_array_mut)
                .ok_or_else(invalid)?;
            if rules.iter().any(|r| {
                r["providerId"] == key
                    && (r.pointer("/config/api/baseUrl") != expected.get("baseUrl")
                        || r.pointer("/config/access/apiKey") != expected.get("apiKey"))
            }) {
                return Err(invalid());
            }
            rules.retain(|r| r["providerId"] != key);
            for section in ["providerModelRules", "manualProviderModelRules"] {
                if let Some(rules) =
                    self.value["config"]["modelConfigRules"][section].as_array_mut()
                {
                    rules.retain(|r| r["providerId"] != key);
                }
            }
            return Ok(());
        }
        let (section, url_pointer) = match app {
            "kimi" => ("providers", pointer(&["providers", &key, "base_url"])),
            "qwen" => (
                "modelProviders",
                pointer(&["modelProviders", &key, "0", "baseUrl"]),
            ),
            "zcode" => (
                "provider",
                pointer(&["provider", &key, "options", "baseURL"]),
            ),
            _ => return Err(invalid()),
        };
        if self.value.get(section).and_then(|v| v.get(&key)).is_none() {
            return Ok(());
        }
        if self.value.pointer(&url_pointer) != expected.get("baseUrl")
            || self.value[section][&key].get("api_key") != expected.get("apiKey")
        {
            return Err(invalid());
        }
        self.value[section]
            .as_object_mut()
            .ok_or_else(invalid)?
            .remove(&key);
        if app == "kimi" {
            if let Some(models) = self.value["models"].as_object_mut() {
                models.retain(|_, m| m["provider"] != key);
            }
        }
        Ok(())
    }
}
use sha2::Digest;
pub fn patch_toml(
    item: &mut toml_edit::Item,
    before: &Value,
    after: &Value,
) -> Result<(), AppError> {
    if before == after {
        return Ok(());
    }
    if let Some(values) = after.as_object() {
        if !item.is_table_like() {
            *item = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let table = item.as_table_like_mut().ok_or_else(invalid)?;
        if let Some(old) = before.as_object() {
            for key in old.keys().filter(|k| !values.contains_key(*k)) {
                table.remove(key);
            }
        }
        for (key, value) in values {
            if before.get(key) == Some(value) {
                continue;
            }
            if table.get(key).is_none() {
                table.insert(key, toml_edit::Item::Table(toml_edit::Table::new()));
            }
            patch_toml(table.get_mut(key).ok_or_else(invalid)?, &before[key], value)?;
        }
    } else {
        let serialized = toml::to_string(&json!({"value":after})).map_err(|_| invalid())?;
        let mut doc = serialized
            .parse::<toml_edit::DocumentMut>()
            .map_err(|_| invalid())?;
        *item = doc.as_table_mut().remove("value").ok_or_else(invalid)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
pub struct Backup {
    pub path: PathBuf,
    pub routes: Vec<Route>,
}
pub fn enabled_key(app: &str) -> String {
    format!("{app}_proxy_enabled")
}
pub async fn restore(db: &crate::database::Database, app: &str) -> Result<(), AppError> {
    if let Some(saved) = db.get_live_backup(app).await? {
        let backup: Backup = serde_json::from_str(&saved.original_config).map_err(|_| invalid())?;
        if !backup.path.try_exists().map_err(|_| invalid())? {
            db.delete_live_backup(app).await?;
            return Ok(());
        }
        let mut doc = Document::read(app, &backup.path)?;
        doc.restore(&backup.routes)?;
        doc.write(&backup.path)?;
        db.delete_live_backup(app).await?;
    }
    Ok(())
}
pub fn zcode_builtin() -> Result<Value, AppError> {
    fn collect(root: &Path, depth: u8, files: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file() && entry.file_name() == "zcode-builtin.json" {
                files.push(entry.path());
            } else if kind.is_dir() && depth > 0 {
                collect(&entry.path(), depth - 1, files);
            }
        }
    }
    let root = zcode_paths(&crate::config::get_home_dir(), &|key| std::env::var_os(key))
        .dir
        .join("runtime/provider");
    let mut files = Vec::new();
    collect(&root, 4, &mut files);
    files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    let file = files.last().ok_or_else(invalid)?;
    serde_json::from_slice(&std::fs::read(file).map_err(|_| invalid())?).map_err(|_| invalid())
}
pub async fn enable(
    db: &crate::database::Database,
    app: &str,
    origin: &str,
) -> Result<(), AppError> {
    if !supported(app) {
        return Err(invalid());
    }
    if app == "glm" {
        return Err(glm_native_config_unsupported());
    }
    restore(db, app).await?;
    let path = config_path(app)?;
    let mut doc = Document::read(app, &path)?;
    let added = if app == "zcode" {
        doc.prepare_zcode_official(&zcode_builtin()?)?
    } else {
        Vec::new()
    };
    let mut routes = doc.route(app, origin)?;
    for route in &mut routes {
        if let Some(rule) = route
            .pointer
            .strip_suffix("/config/api/baseUrl")
            .and_then(|path| doc.value.pointer(path))
        {
            route.created_provider = added
                .iter()
                .find(|created| created["providerId"] == rule["providerId"])
                .cloned();
        }
    }
    let backup = Backup {
        path: path.clone(),
        routes,
    };
    db.save_live_backup(app, &serde_json::to_string(&backup).map_err(|_| invalid())?)
        .await?;
    doc.write(&path)?;
    db.set_setting(&enabled_key(app), "true")?;
    Ok(())
}

pub fn migrate_legacy_kimi_provider_names(
    db: &crate::database::Database,
) -> Result<usize, AppError> {
    let path = config_path("kimi")?;
    let mut doc = Document::read("kimi", &path)?;
    let mut migrated = 0;
    for provider in db
        .get_all_providers("kimi")?
        .into_values()
        .filter(|provider| provider.category.as_deref() != Some("official"))
    {
        let key = format!("varyai-{}", provider.id);
        let Some(group) = doc.value["providers"].get(&key) else {
            continue;
        };
        if provider.name.trim() == key {
            continue;
        }
        if group.get("oauth").is_some()
            || !matches!(
                group["type"].as_str(),
                Some("openai" | "openai_legacy" | "openai_responses" | "anthropic")
            )
        {
            return Err(invalid());
        }
        let references: Vec<_> = doc.value["models"]
            .as_object()
            .ok_or_else(invalid)?
            .iter()
            .filter(|(_, model)| model["provider"] == key)
            .collect();
        if references.is_empty() {
            continue;
        }
        if references.iter().any(|(alias, model)| {
            model["model"]
                .as_str()
                .is_none_or(|wire| **alias != format!("{key}-{wire}"))
        }) {
            return Err(invalid());
        }
        doc.rename_kimi_provider(&key, &provider.name)?;
        migrated += 1;
    }
    if migrated > 0 {
        // Startup recovery must restore old route pointers before names change.
        if futures::executor::block_on(db.get_live_backup("kimi"))?.is_some() {
            return Err(invalid());
        }
        doc.write(&path)?;
    }
    Ok(migrated)
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn zcode_honors_an_absolute_native_provider_config_path(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let normal = dir.path().join(".zcode/v2/provider_config.json");
        let explicit = dir.path().join("custom-config.json");
        let resolve = |file: &Path| {
            zcode_paths(dir.path(), &|key| {
                (key == "ZCODE_PERSONAL_PROVIDER_CONFIG_FILE").then(|| file.into())
            })
            .provider
        };
        assert_eq!(zcode_paths(dir.path(), &|_| None).provider, normal);
        assert_eq!(resolve(Path::new("relative.json")), normal);
        assert_eq!(resolve(&explicit), explicit);
        Ok(())
    }

    fn provider() -> Value {
        json!({"baseUrl":"https://models.example/v1","apiKey":"synthetic-test-key","protocol":"openai","models":[{"model":"alpha"},{"model":"beta"}]})
    }

    #[tokio::test]
    async fn recovery_respects_externally_deleted_configuration() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("removed.json");
        let db = crate::database::Database::memory().expect("db");
        let backup = Backup {
            path: path.clone(),
            routes: vec![],
        };
        db.save_live_backup("qwen", &serde_json::to_string(&backup).expect("encode"))
            .await
            .expect("backup");
        restore(&db, "qwen").await.expect("restore deleted file");
        assert!(!path.exists());
        assert!(db.get_live_backup("qwen").await.expect("backup").is_none());
    }

    #[test]
    fn zcode_data_directory_drives_the_personal_catalog() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let home = dir.path();
        let settings = home.join(".zcode/v2/setting.json");
        std::fs::create_dir_all(home.join(".zcode/v2"))?;
        let active = home.join("custom data");
        let env = |key: &str| match key {
            "ZCODE_DATA_BASE_DIR" => Some(home.join("environment").into_os_string()),
            "HOME" => Some(home.join("node").into_os_string()),
            _ => None,
        };
        for input in [
            "invalid",
            r#"{"dataBaseDir":"relative"}"#,
            r#"{"dataBaseDir":" "}"#,
        ] {
            std::fs::write(&settings, input)?;
            assert_eq!(
                zcode_paths(home, &env).dir,
                home.join("environment/.zcode/v2")
            );
        }
        let isolated = zcode_paths(home, &|_| Some(active.clone().into_os_string()));
        assert_eq!(
            isolated.provider,
            home.join(".zcode/v2/provider_config.json")
        );
        std::fs::write(&settings, json!({"dataBaseDir": active}).to_string())?;
        let paths = zcode_paths(home, &env);
        assert_eq!(
            paths.provider,
            active.join(".zcode/v2/provider_config.json")
        );
        assert_eq!(paths.dir, active.join(".zcode/v2"));
        std::fs::write(home.join(".zcode/v2/provider_config.json"), "{}")?;
        assert!(!crate::misc_commands::zcode_config_installed(home, &env));
        std::fs::create_dir_all(&paths.dir)?;
        std::fs::write(paths.provider, "{}")?;
        assert!(crate::misc_commands::zcode_config_installed(home, &env));
        let explicit = home.join("explicit.json");
        assert_eq!(
            zcode_paths(home, &|key| (key == "ZCODE_PERSONAL_PROVIDER_CONFIG_FILE")
                .then(|| explicit.clone().into_os_string()))
            .provider,
            explicit
        );
        Ok(())
    }

    #[test]
    fn zcode_reconnect_publishes_selectable_models_for_both_account_regions() {
        for account in ["account:zai-start-plan", "account:bigmodel-start-plan"] {
            let native =
                json!({"providerId":account, "enabled":false,"config":{"visibility":"hidden"}});
            let mut doc = Document::parse("zcode", "{}").expect("doc");
            let config = provider();
            doc.apply("zcode", "shared-catalog", "Vary AI", &config)
                .expect("initial");
            let rules = &mut doc.value["config"]["providerConfigRules"]["providerRules"];
            rules[0]["enabled"] = json!(false);
            rules[0]["config"]["visibility"] = json!("hidden");
            rules.as_array_mut().expect("rules").push(native.clone());
            let models = &mut doc.value["config"]["modelConfigRules"];
            models
                .as_object_mut()
                .expect("models")
                .remove("manualProviderModelRules");
            doc.apply("zcode", "shared-catalog", "Vary AI", &config)
                .expect("reconnect");
            let rules = &doc.value["config"]["providerConfigRules"]["providerRules"];
            assert_ne!(rules[0]["enabled"], false);
            assert_ne!(rules[0]["config"]["visibility"], "hidden");
            assert_eq!(rules[1], native);
            assert_eq!(
                doc.value["config"]["modelConfigRules"]["manualProviderModelRules"],
                json!([])
            );
            let foreign = json!({"providerId":account,"modelId":"alpha","config":{}});
            doc.value["config"]["modelConfigRules"]["manualProviderModelRules"] = json!([
                foreign, {"providerId":"varyai-shared-catalog","modelId":"alpha","config":{}}
            ]);
            doc.apply("zcode", "shared-catalog", "Vary AI", &config)
                .expect("update");
            assert_eq!(
                doc.value["config"]["modelConfigRules"]["manualProviderModelRules"],
                json!([foreign])
            );
        }
    }

    #[test]
    fn zcode_model_updates_preserve_native_capabilities_and_context_options() {
        let mut doc = Document::parse("zcode", "{}").expect("doc");
        doc.apply("zcode", "saved", "Gateway", &provider())
            .expect("apply");
        doc.value["config"]["modelConfigRules"]["providerModelRules"][0]["config"]["properties"] =
            json!({"contextWindow":32768,"nativeCapability":true});
        doc.apply("zcode", "saved", "Gateway", &provider())
            .expect("update");
        assert_eq!(
            doc.value["config"]["modelConfigRules"]["providerModelRules"][0]["config"]
                ["properties"],
            json!({"contextWindow":32768,"nativeCapability":true})
        );
    }

    #[test]
    fn removing_a_provider_preserves_credentials_edited_in_the_native_client() {
        for app in ["kimi", "qwen", "zcode"] {
            let mut doc = Document::parse(app, if app == "kimi" { "" } else { "{}" }).expect("doc");
            doc.apply(app, "saved", "Gateway", &provider())
                .expect("apply");
            match app {
                "kimi" => {
                    doc.value["providers"]["Gateway"]["api_key"] = json!("synthetic-external-edit")
                }
                "qwen" => {
                    doc.value["env"]["VARYAI_saved_API_KEY"] = json!("synthetic-external-edit")
                }
                _ => {
                    doc.value["config"]["providerConfigRules"]["providerRules"][0]["config"]
                        ["access"]["apiKey"] = json!("synthetic-external-edit")
                }
            }
            let before = doc.value.clone();
            assert!(
                doc.remove(app, "saved", &provider()).is_err(),
                "{app} must preserve external edits"
            );
            assert_eq!(doc.value, before);
        }
    }

    #[test]
    fn missing_native_endpoints_cannot_claim_successful_takeover() {
        for app in ["kimi", "qwen", "zcode"] {
            let mut doc = Document::parse(app, if app == "kimi" { "" } else { "{}" }).expect("doc");
            assert!(doc.route(app, "http://127.0.0.1:1234").is_err());
        }
    }

    #[test]
    fn concurrent_file_deletion_is_not_undone_by_config_write() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{}").expect("write");
        let doc = Document::read("qwen", &path).expect("read");
        std::fs::remove_file(&path).expect("external delete");
        assert!(doc.write(&path).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn updating_kimi_models_prunes_removed_models_and_preserves_native_options() {
        let mut doc = Document::parse("kimi", "").expect("parse");
        doc.apply("kimi", "saved", "Gateway", &provider())
            .expect("apply");
        doc.value["providers"]["Gateway"]["custom_headers"] = json!({"x-test":"preserve"});
        doc.value["models"]["varyai-saved-alpha"]["capabilities"] = json!(["vision"]);
        let mut next = provider();
        next["models"] = json!([{"model":"alpha"}]);
        doc.apply("kimi", "saved", "Gateway", &next)
            .expect("update");
        assert!(doc.value["models"].get("varyai-saved-beta").is_none());
        assert_eq!(
            doc.value["providers"]["Gateway"]["custom_headers"],
            json!({"x-test":"preserve"})
        );
        assert_eq!(
            doc.value["models"]["varyai-saved-alpha"]["capabilities"],
            json!(["vision"])
        );
    }

    #[test]
    fn qwen_same_model_keeps_distinct_protocols_endpoints_and_selection() {
        let mut doc = Document::parse("qwen", "{}").expect("parse");
        let chat = provider();
        doc.apply("qwen", "chat", "Chat", &chat)
            .expect("apply chat");
        let mut responses = chat.clone();
        responses["protocol"] = json!("openai-responses");
        doc.apply("qwen", "responses", "Responses", &responses)
            .expect("apply responses with same model");
        assert_eq!(
            doc.value["security"]["auth"]["selectedType"],
            "openai-responses"
        );
        assert!(doc.selection_owned("qwen", Some("responses")));
        assert!(!doc.selection_owned("qwen", Some("chat")));
        let selection = doc.selection("qwen");
        assert!(doc.selection_available("qwen", &selection));
        let mut alternate = chat.clone();
        alternate["baseUrl"] = json!("https://alternate.example/v1");
        doc.apply("qwen", "alternate", "Alternate", &alternate)
            .expect("apply alternate endpoint");
        assert!(doc.selection_owned("qwen", Some("alternate")));
        assert!(!doc.selection_owned("qwen", Some("chat")));
        doc.set_selection("qwen", &selection)
            .expect("restore response selection");
        assert_eq!(doc.value["model"]["baseUrl"], responses["baseUrl"]);
        let routes = doc.route("qwen", "http://127.0.0.1:1234").expect("route");
        let selected = routes
            .iter()
            .find(|route| route.provider_id == "responses" && route.models == ["alpha"])
            .expect("selected route");
        assert_eq!(doc.value["model"]["baseUrl"], selected.local);
        assert!(doc.selection_owned("qwen", Some("responses")));
        doc.restore(&routes).expect("restore");
        assert_eq!(doc.value["model"]["baseUrl"], responses["baseUrl"]);
        assert!(
            doc.apply("qwen", "duplicate", "Duplicate", &chat).is_err(),
            "identical native identities remain ambiguous"
        );
    }

    #[test]
    fn qwen_model_routes_stay_stable_when_native_entries_move() {
        let mut doc = Document::parse("qwen", "{}").expect("parse");
        doc.apply("qwen", "saved", "Gateway", &provider())
            .expect("apply");
        let routes = doc.route("qwen", "http://127.0.0.1:1234").expect("route");
        let original = routes
            .iter()
            .find(|r| r.models == ["alpha"])
            .expect("alpha")
            .local
            .clone();
        doc.restore(&routes).expect("restore");
        doc.value["modelProviders"]["openai"]
            .as_array_mut()
            .expect("models")
            .reverse();
        let routes = doc
            .route("qwen", "http://127.0.0.1:1234")
            .expect("route reordered");
        assert_eq!(
            routes
                .iter()
                .find(|r| r.models == ["alpha"])
                .expect("alpha")
                .local,
            original
        );
    }

    #[test]
    fn qwen_protocol_update_removes_previous_owned_protocol_entries() {
        let mut doc = Document::parse("qwen", "{}").expect("parse");
        doc.apply("qwen", "saved", "Gateway", &provider())
            .expect("apply");
        let mut next = provider();
        next["protocol"] = json!("anthropic");
        doc.apply("qwen", "saved", "Gateway", &next)
            .expect("update");
        assert!(doc.value["modelProviders"]["openai"]
            .as_array()
            .expect("array")
            .is_empty());
        assert_eq!(
            doc.value["modelProviders"]["anthropic"]
                .as_array()
                .expect("array")
                .len(),
            2
        );
    }

    #[test]
    fn kimi_projects_multiple_models_without_touching_login_or_unrelated_toml() {
        let original = "# user settings\ndefault_model = 'official'\n[providers.official]\ntype = 'kimi'\nbase_url = 'https://api.kimi.com/coding/v1'\n[providers.official.oauth]\nstorage = 'file'\nkey = 'oauth/kimi-code'\n[models.official]\nprovider = 'official'\nmodel = 'kimi-test'\nmax_context_size = 200000\n";
        let mut doc = Document::parse("kimi", original).expect("parse");
        doc.apply("kimi", "saved", "Gateway", &provider())
            .expect("apply");
        let serialized = doc.encode().expect("encode");
        assert!(serialized.contains("# user settings"));
        let value = Document::parse("kimi", &serialized)
            .expect("roundtrip")
            .value;
        assert_eq!(
            value["providers"]["official"]["oauth"]["key"],
            "oauth/kimi-code"
        );
        assert_eq!(value["models"]["varyai-saved-beta"]["model"], "beta");
        assert_eq!(value["default_model"], "varyai-saved-alpha");
    }

    #[test]
    fn kimi_provider_groups_follow_the_saved_name_and_keep_stable_model_aliases() {
        let mut doc = Document::parse("kimi", "").expect("parse");
        doc.apply("kimi", "saved", "Company", &provider())
            .expect("apply");
        assert!(doc.value["providers"].get("Company").is_some());
        assert_eq!(
            doc.value["models"]["varyai-saved-alpha"]["provider"],
            "Company"
        );
        let selection = doc.selection("kimi");
        doc.apply("kimi", "saved", "Renamed Company", &provider())
            .expect("rename");
        assert!(doc.value["providers"].get("Company").is_none());
        assert_eq!(
            doc.value["models"]["varyai-saved-alpha"]["provider"],
            "Renamed Company"
        );
        assert_eq!(doc.selection("kimi"), selection);
        let routes = doc.route("kimi", "http://127.0.0.1:1234").expect("route");
        assert_eq!(routes[0].provider_id, "saved");
        doc.restore(&routes).expect("restore");
        doc.remove("kimi", "saved", &provider()).expect("remove");
        assert!(doc.value["providers"].get("Renamed Company").is_none());
    }

    #[test]
    fn kimi_provider_name_migrates_legacy_groups_without_overwriting_native_groups() {
        let original = json!({
            "providers": {"varyai-saved": {"type":"openai", "base_url":"https://models.example/v1", "api_key":"synthetic-test-key", "custom_headers":{"x-keep":"yes"}}, "Native": {"type":"kimi", "base_url":"https://native.example/v1", "api_key":"synthetic-native"}},
            "models": {"varyai-saved-alpha":{"provider":"varyai-saved", "model":"alpha", "max_context_size":200000}},
            "default_model":"varyai-saved-alpha"
        });
        let mut doc = Document::parse("kimi", "").expect("parse");
        doc.value = original.clone();
        assert!(doc.apply("kimi", "saved", "Native", &provider()).is_err());
        assert_eq!(doc.value, original);
        doc.apply("kimi", "saved", "Company", &provider())
            .expect("migrate");
        assert_eq!(
            doc.value["providers"]["Company"]["custom_headers"]["x-keep"],
            "yes"
        );
        assert_eq!(
            doc.value["providers"]["Native"],
            original["providers"]["Native"]
        );
        assert!(doc.value["providers"].get("varyai-saved").is_none());
    }

    fn legacy_kimi_upgrade_fixture(path: &Path) -> crate::database::Database {
        let db = crate::database::Database::memory().expect("db");
        for (id, name) in [("saved", "Company"), ("spare", "Alternative")] {
            db.save_provider(
                "kimi",
                &crate::provider::Provider::with_id(id.into(), name.into(), provider(), None),
            )
            .expect("save");
        }
        db.set_current_provider("kimi", "saved").expect("current");
        std::fs::write(
            path,
            r#"# Unrelated user settings must survive an upgrade.
default_model = "varyai-saved-beta"
[providers.official]
type = "kimi"
base_url = "https://native.example/v1"
[providers.official.oauth]
storage = "file"
key = "oauth/synthetic"
[providers.manual]
type = "openai"
base_url = "https://manual.example/v1"
api_key = "synthetic-native"
[providers.varyai-saved]
type = "openai"
base_url = "https://models.example/v1"
api_key = "synthetic-test-key"
[providers.varyai-saved.custom_headers]
x-keep = "synthetic-header"
[providers.varyai-spare]
type = "openai"
base_url = "https://models.example/v1"
api_key = "synthetic-test-key"
[models.official]
provider = "official"
model = "native"
[models.manual]
provider = "manual"
model = "manual"
[models.varyai-saved-alpha]
provider = "varyai-saved"
model = "alpha"
max_context_size = 12345
[models.varyai-saved-beta]
provider = "varyai-saved"
model = "beta"
base_url = "https://override.example/v1"
[models.varyai-spare-alpha]
provider = "varyai-spare"
model = "alpha"
"#,
        )
        .expect("legacy configuration");
        db
    }

    #[test]
    fn kimi_upgrade_migrates_legacy_names_without_changing_models_or_login() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("config.toml");
        with_test_config(&path, || {
            let db = legacy_kimi_upgrade_fixture(&path);
            let original = Document::read("kimi", &path).expect("original").value;
            let saved = db.get_all_providers("kimi").expect("providers");
            assert_eq!(migrate_legacy_kimi_provider_names(&db).expect("migrate"), 2);
            let updated = Document::read("kimi", &path).expect("updated").value;
            let mut expected = original;
            for (old, new) in [("varyai-saved", "Company"), ("varyai-spare", "Alternative")] {
                let group = expected["providers"]
                    .as_object_mut()
                    .expect("groups")
                    .remove(old)
                    .expect("legacy");
                expected["providers"][new] = group;
                for model in expected["models"]
                    .as_object_mut()
                    .expect("models")
                    .values_mut()
                {
                    if model["provider"] == old {
                        model["provider"] = json!(new);
                    }
                }
            }
            assert_eq!(updated, expected);
            assert_eq!(
                db.get_current_provider("kimi")
                    .expect("selection")
                    .as_deref(),
                Some("saved")
            );
            assert_eq!(
                serde_json::to_value(db.get_all_providers("kimi").expect("providers"))
                    .expect("json"),
                serde_json::to_value(saved).expect("json")
            );
            let bytes = std::fs::read(&path).expect("bytes");
            assert!(String::from_utf8_lossy(&bytes).contains("# Unrelated user settings"));
            assert_eq!(migrate_legacy_kimi_provider_names(&db).expect("repeat"), 0);
            assert_eq!(std::fs::read(&path).expect("unchanged bytes"), bytes);
        });
    }

    #[test]
    fn kimi_upgrade_does_not_create_missing_configuration_or_claim_unknown_groups() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("config.toml");
        with_test_config(&path, || {
            let db = crate::database::Database::memory().expect("db");
            assert_eq!(migrate_legacy_kimi_provider_names(&db).expect("missing"), 0);
            assert!(!path.exists());
            let db = legacy_kimi_upgrade_fixture(&path);
            db.delete_provider("kimi", "saved").expect("delete saved");
            db.delete_provider("kimi", "spare").expect("delete spare");
            let bytes = std::fs::read(&path).expect("bytes");
            assert_eq!(migrate_legacy_kimi_provider_names(&db).expect("unknown"), 0);
            assert_eq!(std::fs::read(&path).expect("unchanged bytes"), bytes);
        });
    }

    #[test]
    fn kimi_upgrade_preserves_all_bytes_when_legacy_ownership_or_names_conflict() {
        for case in ["name", "foreign-model", "oauth", "official", "malformed"] {
            let dir = tempfile::tempdir().expect("dir");
            let path = dir.path().join("config.toml");
            with_test_config(&path, || {
                let db = legacy_kimi_upgrade_fixture(&path);
                let mut doc = Document::read("kimi", &path).expect("document");
                match case {
                    "name" => {
                        doc.value["providers"]["Company"] = doc.value["providers"]["manual"].clone()
                    }
                    "foreign-model" => {
                        doc.value["models"]["manual"]["provider"] = json!("varyai-saved")
                    }
                    "oauth" => {
                        doc.value["providers"]["varyai-saved"]["oauth"] =
                            json!({"key":"oauth/synthetic"})
                    }
                    "official" => doc.value["providers"]["varyai-saved"]["type"] = json!("kimi"),
                    "malformed" => {}
                    _ => unreachable!(),
                }
                doc.write(&path).expect("fixture");
                if case == "malformed" {
                    std::fs::write(&path, "[malformed").expect("malformed fixture");
                }
                let bytes = std::fs::read(&path).expect("bytes");
                assert!(migrate_legacy_kimi_provider_names(&db).is_err(), "{case}");
                assert_eq!(
                    std::fs::read(&path).expect("unchanged bytes"),
                    bytes,
                    "{case}"
                );
            });
        }
    }

    #[test]
    fn kimi_upgrade_defers_active_routes_then_rebuilds_and_restores_renamed_pointers() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("config.toml");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("dynamic port");
        let origin = format!("http://{}", listener.local_addr().expect("address"));
        with_test_config(&path, || {
            let db = legacy_kimi_upgrade_fixture(&path);
            futures::executor::block_on(enable(&db, "kimi", &origin)).expect("route legacy");
            let bytes = std::fs::read(&path).expect("routed bytes");
            let backup = futures::executor::block_on(db.get_live_backup("kimi"))
                .expect("backup")
                .expect("present");
            assert!(migrate_legacy_kimi_provider_names(&db).is_err());
            assert_eq!(std::fs::read(&path).expect("unchanged bytes"), bytes);
            assert_eq!(
                futures::executor::block_on(db.get_live_backup("kimi"))
                    .expect("backup")
                    .expect("present")
                    .original_config,
                backup.original_config
            );
            futures::executor::block_on(restore(&db, "kimi")).expect("startup recovery");
            assert_eq!(migrate_legacy_kimi_provider_names(&db).expect("migrate"), 2);
            let renamed = Document::read("kimi", &path).expect("renamed").value;
            futures::executor::block_on(enable(&db, "kimi", &origin)).expect("restore routing");
            let backup = futures::executor::block_on(db.get_live_backup("kimi"))
                .expect("backup")
                .expect("present");
            let backup: Backup = serde_json::from_str(&backup.original_config).expect("decode");
            assert!(backup
                .routes
                .iter()
                .any(|route| route.pointer == "/providers/Company/base_url"));
            assert!(backup
                .routes
                .iter()
                .all(|route| !route.pointer.contains("/providers/varyai-")));
            futures::executor::block_on(restore(&db, "kimi")).expect("restore direct endpoints");
            assert_eq!(
                Document::read("kimi", &path).expect("restored").value,
                renamed
            );
        });
    }

    #[test]
    fn qwen_uses_independent_provider_and_environment_key() {
        let original = json!({"modelProviders":{"openai":[{"id":"existing","baseUrl":"https://user.example/v1","envKey":"USER_KEY"}]},"env":{"USER_KEY":"keep"},"unknown":true});
        let mut doc = Document::parse("qwen", &original.to_string()).expect("parse");
        doc.apply("qwen", "saved", "Gateway", &provider())
            .expect("apply");
        assert_eq!(
            doc.value["modelProviders"]["openai"][0],
            original["modelProviders"]["openai"][0]
        );
        assert_eq!(doc.value["modelProviders"]["openai"][1]["id"], "alpha");
        assert_eq!(doc.value["modelProviders"]["openai"][2]["id"], "beta");
        assert_eq!(
            doc.value["modelProviders"]["openai"][1]["envKey"],
            "VARYAI_saved_API_KEY"
        );
        assert_eq!(doc.value["security"]["auth"]["selectedType"], "openai");
        assert_eq!(doc.value["env"]["USER_KEY"], "keep");
    }

    #[test]
    fn zcode_route_ids_keep_provider_identity_when_other_models_are_removed() {
        let mut doc = Document::parse("zcode", "{}").expect("doc");
        doc.apply("zcode", "first", "First", &provider())
            .expect("first");
        doc.apply("zcode", "second", "Second", &provider())
            .expect("second");
        let original = doc.route("zcode", "http://127.0.0.1:1234").expect("route");
        let first_id = original
            .iter()
            .find(|r| r.provider_id == "first")
            .expect("first route")
            .id
            .clone();
        let second_id = original
            .iter()
            .find(|r| r.provider_id == "second")
            .expect("second route")
            .id
            .clone();
        doc.restore(&original).expect("restore");
        doc.remove("zcode", "first", &provider())
            .expect("withdraw first");
        let remaining = doc
            .route("zcode", "http://127.0.0.1:1234")
            .expect("reroute");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].provider_id, "second");
        assert_eq!(remaining[0].id, second_id);
        assert_ne!(
            remaining[0].id, first_id,
            "a removed model route must not become another provider's route"
        );
    }

    #[test]
    fn zcode_uses_current_desktop_provider_rules_and_preserves_native_login() {
        let original = json!({"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"account:bigmodel-start-plan","config":{"api":{"type":"anthropic-messages","baseUrl":"https://zcode.z.ai/api/v1/zcode-plan/anthropic"}}}]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}});
        let mut doc = Document::parse("zcode", &original.to_string()).expect("parse");
        doc.apply("zcode", "saved", "Gateway", &provider())
            .expect("apply");
        let rules = doc
            .value
            .pointer("/config/providerConfigRules/providerRules")
            .and_then(Value::as_array)
            .expect("native rules");
        assert_eq!(
            rules[0],
            original["config"]["providerConfigRules"]["providerRules"][0]
        );
        assert_eq!(rules[1]["providerId"], "varyai-saved");
        assert_eq!(
            rules[1]["config"]["api"]["baseUrl"],
            "https://models.example/v1"
        );
        assert_eq!(
            rules[1]["config"]["personalModelIds"],
            json!(["alpha", "beta"])
        );
        assert_eq!(
            doc.value["config"]["defaultModelSelection"]["options"]["reasoningLevel"],
            "disabled"
        );
        assert!(doc.value.get("provider").is_none());
        let routes = doc.route("zcode", "http://127.0.0.1:1234").expect("route");
        assert_eq!(routes.len(), 2);
        assert!(routes.iter().any(|r| r.provider_id == "saved"));
        doc.restore(&routes).expect("restore");
        doc.remove("zcode", "saved", &provider()).expect("remove");
        assert_eq!(
            doc.value["config"]["providerConfigRules"]["providerRules"],
            original["config"]["providerConfigRules"]["providerRules"]
        );
    }

    #[test]
    fn takeover_restores_only_its_own_endpoint_and_preserves_external_edits() {
        let mut doc = Document::parse("kimi", "[providers.native]\ntype='kimi'\nbase_url='https://api.kimi.com/coding/v1'\n[models.a]\nprovider='native'\nmodel='a'\n").expect("parse");
        let routes = doc.route("kimi", "http://127.0.0.1:1234").expect("route");
        assert_eq!(routes.len(), 1);
        assert!(doc.value["providers"]["native"]["base_url"]
            .as_str()
            .expect("endpoint")
            .contains("/agents/kimi/"));
        doc.value["theme"] = json!("light");
        doc.restore(&routes).expect("restore");
        assert_eq!(
            doc.value["providers"]["native"]["base_url"],
            "https://api.kimi.com/coding/v1"
        );
        assert_eq!(doc.value["theme"], "light");
        doc.value["providers"]["native"]["base_url"] = json!("https://user-edited.example/v1");
        doc.restore(&routes).expect("preserve edited endpoint");
        assert_eq!(
            doc.value["providers"]["native"]["base_url"],
            "https://user-edited.example/v1"
        );
    }

    #[test]
    fn kimi_routes_model_specific_endpoint_overrides() {
        let mut doc = Document::parse("kimi", "[providers.native]\ntype='openai'\nbase_url='https://default.example/v1'\n[models.a]\nprovider='native'\nmodel='a'\nbase_url='https://override.example/v1'\n").expect("parse");
        let routes = doc.route("kimi", "http://127.0.0.1:1234").expect("route");
        assert!(routes
            .iter()
            .any(|r| r.upstream == "https://override.example/v1"));
        assert!(doc.value["models"]["a"]["base_url"]
            .as_str()
            .expect("base")
            .starts_with("http://127.0.0.1:1234/agents/kimi/"));
        doc.restore(&routes).expect("restore");
        assert_eq!(
            doc.value["models"]["a"]["base_url"],
            "https://override.example/v1"
        );
    }

    #[test]
    fn qwen_removes_only_owned_models_after_array_reordering() {
        let mut doc = Document::parse("qwen", "{}").expect("parse");
        doc.apply("qwen", "saved", "Gateway", &provider())
            .expect("apply");
        let routes = doc.route("qwen", "http://127.0.0.1:1234").expect("route");
        assert!(routes.iter().all(|r| r.provider_id == "saved"));
        doc.value["modelProviders"]["openai"]
            .as_array_mut()
            .expect("models")
            .reverse();
        doc.restore(&routes).expect("restore");
        doc.value["modelProviders"]["openai"]
            .as_array_mut()
            .expect("models")
            .push(json!({"id":"user-model","baseUrl":"https://user.example","envKey":"USER_KEY"}));
        doc.remove("qwen", "saved", &provider()).expect("remove");
        assert_eq!(
            doc.value["modelProviders"]["openai"]
                .as_array()
                .expect("models")
                .len(),
            1
        );
        assert_eq!(doc.value["modelProviders"]["openai"][0]["id"], "user-model");
        assert!(doc.value["env"].get("VARYAI_saved_API_KEY").is_none());
    }

    #[test]
    fn zcode_official_defaults_route_without_copying_account_credentials_and_restore_cleanly() {
        let mut doc=Document::parse("zcode",r#"{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}"#).expect("parse");
        let original = doc.value.clone();
        let builtin = json!({"config":{"providerConfigRules":{"providerRules":[{"providerId":"account:bigmodel-start-plan","config":{"access":{"type":"zhipu-account","mode":"start-plan"},"api":{"type":"anthropic-messages","baseUrl":"https://zcode.z.ai/api/v1/zcode-plan/anthropic"},"builtinModelIds":["glm-test"]}}]}}});
        let added = doc.prepare_zcode_official(&builtin).expect("defaults");
        let mut routes = doc.route("zcode", "http://127.0.0.1:1234").expect("route");
        for route in &mut routes {
            route.created_provider = added
                .iter()
                .find(|rule| {
                    rule.pointer("/config/api/baseUrl").and_then(Value::as_str)
                        == Some(route.upstream.as_str())
                })
                .cloned();
        }
        assert!(
            routes[0].local.ends_with("/anthropic"),
            "Preserve the suffix the native SDK uses to append /v1"
        );
        assert_eq!(routes.len(), 1);
        assert!(
            doc.value["config"]["providerConfigRules"]["providerRules"][0]["config"]
                .get("access")
                .is_none()
        );
        doc.restore(&routes).expect("restore");
        assert_eq!(doc.value, original);
    }

    #[test]
    fn reject_unsupported_protocols_and_never_invent_trae_storage() {
        assert!(validate(&json!({"baseUrl":"file:///tmp/secret","apiKey":"test","protocol":"openai","models":[{"model":"a"}]})).is_err());
        assert!(Document::parse("trae", "{}").is_err());
    }

    #[test]
    fn version_uses_qwen_v1_parses_preview_and_release_versions() {
        for v1 in ["1.0.0-preview.2", "v1.0.0-preview.1", "1.0.0", "V2.3.4"] {
            assert!(version_uses_qwen_v1(v1), "{v1} should use Qwen v1 schema");
        }
        for v0 in ["0.28.4", "v0.25.2", "0.0.1", "", "unknown"] {
            assert!(!version_uses_qwen_v1(v0), "{v0} should use Qwen v0 schema");
        }
    }

    #[test]
    fn qwen_v1_applies_providers_schema_routes_upgrades_and_removes_cleanly() {
        with_test_qwen_version(Some("1.0.0-preview.2"), || {
            let initial = json!({
                "providers": {
                    "custom": {
                        "type": "openai-compatible",
                        "protocol": "openai",
                        "authType": "bearer",
                        "baseUrl": "https://user.example/v1",
                        "apiKey": "synthetic-user-key",
                        "model": "user-model",
                        "models": [{"model": "user-model"}]
                    },
                    "qoder": {}
                },
                "modelProviders": {
                    "openai": [
                        {
                            "id": "legacy-model",
                            "baseUrl": "http://127.0.0.1:15722/connections/qwen/v1",
                            "envKey": "VARYAI_saved_API_KEY"
                        }
                    ]
                },
                "env": {
                    "VARYAI_saved_API_KEY": "legacy-token"
                },
                "model": {
                    "name": "legacy-model",
                    "baseUrl": "http://127.0.0.1:15722/connections/qwen/v1"
                }
            });
            let mut doc = Document::parse("qwen", &initial.to_string()).expect("parse");
            let cfg = provider();
            doc.apply("qwen", "saved", "Gateway", &cfg)
                .expect("apply v1");

            assert!(doc.value.get("modelProviders").is_none());
            assert!(doc.value.get("env").is_none());
            assert!(doc.value["model"].get("baseUrl").is_none());
            assert_eq!(
                doc.value["providers"]["varyai-saved"]["type"],
                "openai-compatible"
            );
            assert_eq!(doc.value["providers"]["varyai-saved"]["protocol"], "openai");
            assert_eq!(doc.value["providers"]["varyai-saved"]["authType"], "bearer");
            assert_eq!(
                doc.value["providers"]["varyai-saved"]["displayName"],
                "Gateway"
            );
            assert_eq!(
                doc.value["providers"]["varyai-saved"]["apiKey"],
                cfg["apiKey"]
            );
            assert_eq!(
                doc.value["providers"]["varyai-saved"]["baseUrl"],
                cfg["baseUrl"]
            );
            assert_eq!(doc.value["providers"]["varyai-saved"]["model"], "alpha");
            assert_eq!(
                doc.value["providers"]["varyai-saved"]["models"][0]["model"],
                "alpha"
            );
            assert_eq!(doc.value["model"]["name"], "varyai-saved/alpha");
            assert_eq!(doc.value["security"]["auth"]["selectedType"], "openai");
            assert!(doc.value["providers"].get("custom").is_some());
            assert!(doc.value["providers"].get("qoder").is_some());
            assert!(doc.selection_owned("qwen", Some("saved")));
            assert!(doc.selection_owned("qwen", None));
            assert!(!doc.selection_owned("qwen", Some("other")));
            let selection = doc.selection("qwen");
            assert!(doc.selection_available("qwen", &selection));

            let routes = doc.route("qwen", "http://127.0.0.1:1234").expect("route");
            assert_eq!(routes.len(), 2);
            assert!(routes.iter().any(|r| r.provider_id == "saved"));
            assert!(routes
                .iter()
                .any(|r| r.upstream == "https://user.example/v1"));
            assert!(doc.value["providers"]["varyai-saved"]["baseUrl"]
                .as_str()
                .is_some_and(|url| url.starts_with("http://127.0.0.1:1234/agents/qwen/")));

            doc.restore(&routes).expect("restore");
            assert_eq!(
                doc.value["providers"]["varyai-saved"]["baseUrl"],
                cfg["baseUrl"]
            );
            assert_eq!(
                doc.value["providers"]["custom"]["baseUrl"],
                "https://user.example/v1"
            );

            doc.remove("qwen", "saved", &cfg).expect("remove");
            assert!(doc.value["providers"].get("varyai-saved").is_none());
            assert!(doc.value["providers"].get("custom").is_some());
        });
    }
}

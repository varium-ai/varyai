//! BosAgent desktop uses a versioned provider registry and encrypted credentials.
use super::{at, put, read, FileEdit, Format, Receipt, FAILED, INVALID_CONFIG};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const PROVIDER: &str = "bosagent-custom-239d6b6f-8855-4c41-ac49-89af51d98683";

#[cfg(any(target_os = "macos", windows, test, feature = "test-support"))]
pub fn profile_directory(identity: &str) -> Option<&'static str> {
    match identity.to_ascii_lowercase().as_str() {
        "dev.bosagent.app.cn" | "bosagentcn.exe" => Some("BosAgent-cn"),
        "dev.bosagent.app.global" | "bosagentglobal.exe" => Some("BosAgent-global"),
        "dev.bosagent.app" | "bosagent.exe" => Some("BosAgent"),
        _ => None,
    }
}

pub fn root() -> Result<PathBuf, String> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(root) = TEST_ROOT.with(|root| root.borrow().clone()) {
        return Ok(root);
    }
    if let Some(home) = std::env::var_os("CC_SWITCH_TEST_HOME").filter(|home| !home.is_empty()) {
        return Ok(PathBuf::from(home).join("BosAgent"));
    }
    #[cfg(any(target_os = "macos", windows))]
    {
        let identity = crate::commands::installed_bosagent_identity().ok_or(FAILED)?;
        let directory = profile_directory(&identity).ok_or(FAILED)?;
        dirs::config_dir()
            .map(|path| path.join(directory))
            .ok_or_else(|| FAILED.into())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    Err(FAILED.into())
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_root(root: Option<PathBuf>) -> Option<PathBuf> {
    TEST_ROOT.with(|slot| slot.replace(root))
}

pub(super) fn uses_root(receipt: &Receipt, root: &Path) -> bool {
    receipt.files.iter().any(|file| {
        matches!(file.format, Format::BosAgentDesktop) && file.path == desktop_path(root)
    })
}

pub fn desktop_path(root: &Path) -> PathBuf {
    root.join("host/desktop.json")
}

pub fn registry(text: Option<&str>) -> Result<Value, String> {
    let Some(text) = text else {
        return Ok(json!({}));
    };
    let native: Value = serde_json::from_str(text).map_err(|_| INVALID_CONFIG)?;
    if native.as_object().is_none_or(|fields| fields.len() != 2) || native["version"] != 1 {
        return Err(INVALID_CONFIG.into());
    }
    let rows = native["connections"]
        .as_array()
        .filter(|rows| rows.len() <= 50)
        .ok_or(INVALID_CONFIG)?;
    let mut connections = serde_json::Map::new();
    for row in rows {
        let id = row["providerId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or(INVALID_CONFIG)?;
        if connections.insert(id.to_owned(), row.clone()).is_some() {
            return Err(INVALID_CONFIG.into());
        }
    }
    if connections.is_empty() {
        return Ok(json!({}));
    }
    Ok(json!({"connections": connections}))
}

pub fn encode_registry(value: &Value) -> Result<String, String> {
    let connections = value["connections"]
        .as_object()
        .into_iter()
        .flat_map(|rows| rows.values())
        .collect::<Vec<_>>();
    serde_json::to_string_pretty(&json!({"version": 1, "connections": connections}))
        .map_err(|_| FAILED.into())
}

pub fn native_model_metadata(model: &Value) -> bool {
    model.get("reasoning").is_none_or(Value::is_boolean)
        && model.get("thinking").is_none_or(|thinking| {
            thinking.as_object().is_some_and(|fields| fields.len() == 3)
                && thinking["mode"] == "effort"
                && thinking["requiresEffort"].is_boolean()
                && thinking["efforts"].as_array().is_some_and(|levels| {
                    !levels.is_empty()
                        && levels.iter().all(|level| {
                            level.as_str().is_some_and(|level| {
                                matches!(
                                    level,
                                    "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                                )
                            })
                        })
                })
        })
}

fn runtime_with_native_metadata(installed: &Value, live: &Value) -> Option<Value> {
    let previous = installed["providers"][PROVIDER]["models"].as_array()?;
    let current = live["providers"][PROVIDER]["models"].as_array()?;
    if previous.len() != current.len() {
        return None;
    }
    let mut normalized = live.clone();
    for (index, (before, after)) in previous.iter().zip(current).enumerate() {
        if !native_model_metadata(after) {
            return None;
        }
        for key in ["reasoning", "thinking"] {
            let model = normalized["providers"][PROVIDER]["models"][index].as_object_mut()?;
            if let Some(value) = before.get(key) {
                model.insert(key.into(), value.clone());
            } else {
                model.remove(key);
            }
        }
    }
    // Compare only our provider; unrelated providers are never adopted.
    (normalized["providers"][PROVIDER] == installed["providers"][PROVIDER]).then(|| {
        let mut next = installed.clone();
        next["providers"][PROVIDER] = live["providers"][PROVIDER].clone();
        next
    })
}

pub fn desktop_document(text: Option<&str>) -> Result<Value, String> {
    let mut state = super::parse(text)?;
    if state.get("version").is_some_and(|version| version != 1) || !state.is_object() {
        return Err(INVALID_CONFIG.into());
    }
    // The client changes this on every native model update. It is not route ownership.
    state
        .as_object_mut()
        .ok_or(INVALID_CONFIG)?
        .remove("configRevision");
    Ok(state)
}

pub fn encode_desktop(value: &Value) -> Result<String, String> {
    let mut state = value.clone();
    state["version"] = json!(1);
    state["configRevision"] = json!(uuid::Uuid::new_v4());
    serde_json::to_string_pretty(&state).map_err(|_| FAILED.into())
}

pub fn starting_model(value: &Value) -> Option<&Value> {
    let provider = value["selectedProvider"].as_str()?;
    value
        .get("authCatalogs")?
        .get(provider)?
        .get("selectedModel")
}

pub(super) fn adopt(receipt: &mut Receipt) -> Result<(), String> {
    if receipt.suspended {
        return Ok(());
    }
    for file in receipt
        .files
        .iter_mut()
        .filter(|file| matches!(file.format, Format::BosAgentRuntime))
    {
        let live = file.format.parse(read(&file.path)?.as_deref())?;
        if let Some(adopted) = runtime_with_native_metadata(&file.installed, &live) {
            file.installed = adopted;
        }
    }
    let file = receipt
        .files
        .iter_mut()
        .find(|file| matches!(file.format, Format::BosAgentDesktop))
        .ok_or(FAILED)?;
    let live = desktop_document(read(&file.path)?.as_deref())?;
    let path = [
        "authCatalogs".into(),
        PROVIDER.into(),
        "selectedModel".into(),
    ];
    if let Some(model) = at(&live, &path).and_then(Value::as_str).filter(|id| {
        file.installed["authCatalogs"][PROVIDER]["models"]
            .as_array()
            .is_some_and(|models| models.iter().any(|row| row["id"] == *id))
    }) {
        receipt.model = receipt
            .model_map
            .get(model)
            .cloned()
            .unwrap_or_else(|| model.to_owned());
        put(&mut file.installed, &path, Some(json!(model)))?;
    }
    let selected = ["selectedProvider".into()];
    if live["selectedProvider"] != PROVIDER
        && file.installed["selectedProvider"] != live["selectedProvider"]
        && live["selectedProvider"]
            .as_str()
            .is_some_and(|id| live["authCatalogs"][id].is_object())
    {
        let mut original = desktop_document(file.original.as_deref())?;
        let selected_value = at(&live, &selected).cloned();
        put(&mut original, &selected, selected_value.clone())?;
        put(&mut file.installed, &selected, selected_value)?;
        file.original = Some(encode_desktop(&original)?);
    }
    Ok(())
}

pub(super) fn preserve_provider(old: &Receipt, next: &mut Receipt) -> Result<(), String> {
    let settings = |file: &&FileEdit| matches!(file.format, Format::BosAgentDesktop);
    let previous = old.files.iter().find(settings).ok_or(FAILED)?;
    let current = next
        .files
        .iter_mut()
        .find(|file| matches!(file.format, Format::BosAgentDesktop))
        .ok_or(FAILED)?;
    let path = ["selectedProvider".into()];
    put(
        &mut current.installed,
        &path,
        at(&previous.installed, &path).cloned(),
    )
}

pub(super) fn owns_changed_endpoint(field: &[String], live: &Value, installed: &Value) -> bool {
    if !matches!(field, [kind, provider] if matches!(kind.as_str(), "connections" | "providers") && provider == PROVIDER)
    {
        return false;
    }
    let (Some(current), Some(previous)) = (at(live, field), at(installed, field)) else {
        return false;
    };
    let Some(base) = current["baseUrl"]
        .as_str()
        .and_then(|url| url::Url::parse(url).ok())
    else {
        return false;
    };
    if base.scheme() != "http"
        || base.host_str() != Some("127.0.0.1")
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
        || base.path() != "/connections/bosagent/v1"
    {
        return false;
    }
    let mut normalized = current.clone();
    normalized["baseUrl"] = previous["baseUrl"].clone();
    &normalized == previous
}

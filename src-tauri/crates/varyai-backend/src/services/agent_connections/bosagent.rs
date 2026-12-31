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
    let mut native: Value = serde_json::from_str(text).map_err(|_| INVALID_CONFIG)?;
    if native["version"] != 1 {
        return Err(INVALID_CONFIG.into());
    }
    let Value::Array(rows) = native["connections"].take() else {
        return Err(INVALID_CONFIG.into());
    };
    if rows.len() > 50 {
        return Err(INVALID_CONFIG.into());
    }
    let mut connections = serde_json::Map::new();
    for row in rows {
        let id = row["providerId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or(INVALID_CONFIG)?;
        if connections.insert(id.to_owned(), row).is_some() {
            return Err(INVALID_CONFIG.into());
        }
    }
    let fields = native.as_object_mut().ok_or(INVALID_CONFIG)?;
    fields.remove("version");
    if connections.is_empty() {
        fields.remove("connections");
    } else {
        fields.insert("connections".into(), Value::Object(connections));
    }
    Ok(native)
}

pub fn encode_registry(value: &Value) -> Result<String, String> {
    let mut native = value.clone();
    native["version"] = json!(1);
    native["connections"] = match native["connections"].take() {
        Value::Object(rows) => Value::Array(rows.into_values().collect()),
        Value::Null => json!([]),
        _ => return Err(INVALID_CONFIG.into()),
    };
    serde_json::to_string_pretty(&native).map_err(|_| FAILED.into())
}

// Keep request overrides out of native metadata, even on nested model rows.
const REQUEST_FIELDS: &[&str] = &[
    "headers",
    "apiKey",
    "baseUrl",
    "api",
    "credentialStoreKey",
    "environmentName",
];

pub fn has_request_override(value: &Value) -> bool {
    REQUEST_FIELDS.iter().any(|key| value.get(*key).is_some())
}

fn copy_extensions(native: &Value, target: &mut Value, managed: &[&str]) {
    let (Some(source), Some(fields)) = (native.as_object(), target.as_object_mut()) else {
        return;
    };
    // Native fields may also disappear between releases or after a user edit.
    let owned = |key: &str| managed.contains(&key) || REQUEST_FIELDS.contains(&key);
    fields.retain(|key, _| owned(key));
    for (key, value) in source {
        if !owned(key) {
            fields.insert(key.clone(), value.clone());
        }
    }
}

/// Use the same ownership rules for status checks and new projections.
pub fn merge_native_fields(format: Format, native: &Value, target: &mut Value) {
    let provider_fields: &[&str] = match format {
        Format::BosAgentRegistry => &["providerId", "label", "models"],
        Format::BosAgentRuntime => &["models", "discovery"],
        Format::BosAgentDesktop => &["models", "selectedModel"],
        _ => return,
    };
    copy_extensions(native, target, provider_fields);
    let model_fields: &[&str] = if matches!(format, Format::BosAgentRuntime) {
        if let Some(discovery) = target.get_mut("discovery") {
            copy_extensions(&native["discovery"], discovery, &["type", "injectV1"]);
        }
        &["id", "name", "omitMaxOutputTokens"]
    } else {
        &["id", "name"]
    };
    let (Some(source), Some(rows)) = (
        native["models"].as_array(),
        target.get_mut("models").and_then(Value::as_array_mut),
    ) else {
        return;
    };
    let by_id: std::collections::HashMap<_, _> = source
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?, row)))
        .collect();
    for row in rows {
        if let Some(model) = row["id"].as_str().and_then(|id| by_id.get(id)) {
            copy_extensions(model, row, model_fields);
        }
    }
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
    for file in &mut receipt.files {
        let section = match file.format {
            Format::BosAgentRuntime => "providers",
            Format::BosAgentRegistry => "connections",
            _ => continue,
        };
        let live = file.format.parse(read(&file.path)?.as_deref())?;
        let Some(current) = live[section].get(PROVIDER) else {
            continue;
        };
        if let Some(installed) = file.installed[section].get_mut(PROVIDER) {
            merge_native_fields(file.format, current, installed);
        }
        // Retain edits to an existing detached runtime on disconnect.
        if matches!(file.format, Format::BosAgentRuntime) && file.original.is_some() {
            let mut baseline = file.format.parse(file.original.as_deref())?;
            if let Some(provider) = baseline[section].get_mut(PROVIDER) {
                let before = provider.clone();
                merge_native_fields(file.format, current, provider);
                if *provider != before {
                    file.original = Some(file.format.encode(file.original.as_deref(), &baseline)?);
                }
            }
        }
    }
    let file = receipt
        .files
        .iter_mut()
        .find(|file| matches!(file.format, Format::BosAgentDesktop))
        .ok_or(FAILED)?;
    let live = desktop_document(read(&file.path)?.as_deref())?;
    if let Some(current) = live["authCatalogs"].get(PROVIDER) {
        if let Some(installed) = file.installed["authCatalogs"].get_mut(PROVIDER) {
            merge_native_fields(file.format, current, installed);
        }
        // Earlier receipts tracked just the models and selection. Remove a generated
        // catalog as a unit so leftover metadata cannot block reconnection.
        let catalog = vec!["authCatalogs".into(), PROVIDER.into()];
        if at(&desktop_document(file.original.as_deref())?, &catalog).is_none() {
            file.fields.retain(|path| !path.starts_with(&catalog));
            file.fields.push(catalog);
        }
    }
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

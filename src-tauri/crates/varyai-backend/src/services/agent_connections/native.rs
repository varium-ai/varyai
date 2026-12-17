use super::*;

const STARTING_MODEL_APPS: &[&str] = &[
    "claude",
    "claude-desktop",
    "codex",
    "pi",
    "gemini",
    "grokbuild",
    "opencode",
    "openclaw",
    "hermes",
    "kimi",
    "qwen",
    "zcode",
    "deepseek-harness",
    "t3code",
    "bosagent",
];

#[derive(Serialize)]
pub struct NativeModel {
    app: &'static str,
    model: Option<String>,
    available: bool,
}

/// Observe only model selection fields. No provider or authentication data leaves this module.
pub fn list() -> Vec<NativeModel> {
    STARTING_MODEL_APPS
        .iter()
        .map(|&app| observe(app))
        .collect()
}

pub fn get(app: &str) -> Result<NativeModel, String> {
    let app = STARTING_MODEL_APPS
        .iter()
        .copied()
        .find(|candidate| *candidate == app)
        .ok_or(FAILED)?;
    Ok(observe(app))
}

fn observe(app: &'static str) -> NativeModel {
    match selection(app) {
        Ok(model) => NativeModel {
            app,
            model,
            available: true,
        },
        Err(_) => NativeModel {
            app,
            model: None,
            available: false,
        },
    }
}

fn selection(app: &str) -> Result<Option<String>, String> {
    let adapter = crate::agent_plugin::global_registry()
        .and_then(|registry| registry.get_by_str(app))
        .and_then(|plugin| plugin.default_model())
        .ok_or_else(|| FAILED.to_owned())?;
    adapter.observe_native_model()
}

pub fn starting_model(app: &str) -> Result<Option<String>, String> {
    if STARTING_MODEL_APPS.contains(&app) {
        selection(app)
    } else {
        Ok(None)
    }
}

pub fn model_string(value: Option<&Value>) -> Result<Option<String>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let text = value.as_str().ok_or(FAILED)?.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.len() > 512
        || text.contains("://")
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c, '?' | '#' | '@' | '\\'))
    {
        return Err(FAILED.into());
    }
    Ok(Some(text.to_owned()))
}

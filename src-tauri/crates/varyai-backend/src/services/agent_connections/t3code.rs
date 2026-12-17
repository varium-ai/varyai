//! T3 Code uses an independent Codex instance, leaving existing logins intact.
use super::{FileEdit, Format, Receipt, FAILED};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn settings_path() -> PathBuf {
    let isolated = std::env::var("CC_SWITCH_TEST_HOME").is_ok_and(|home| !home.trim().is_empty());
    std::env::var_os("T3CODE_HOME")
        .filter(|path| !isolated && !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::get_home_dir().join(".t3"))
        .join("userdata/settings.json")
}

pub fn project(
    settings: &Path,
    catalog: &Value,
    base: &str,
    receipt: &mut Receipt,
) -> Result<(), String> {
    let home = settings.parent().ok_or(FAILED)?.join("varyai-codex");
    let config_path = home.join("config.toml");
    let catalog_path = home.join("models.json");
    let mut catalog = catalog.clone();
    let mut selected = String::new();
    let settings_edit = FileEdit::prepare(settings.to_path_buf(), |value| {
        if value.get("providers").is_some() {
            // Older T3 schemas need an explicit migration in T3 before integration.
            return Err(FAILED.into());
        }
        let visible = crate::services::intent_routing::client::aliases::project_readable(
            &mut catalog,
            &mut receipt.model_map,
        )?;
        selected = crate::services::intent_routing::client::aliases::selected(
            &visible,
            &receipt.model_map,
            &receipt.model,
        )
        .ok_or(FAILED)?
        .to_owned();
        receipt.visible_models = Some(visible);
        let models = catalog["models"].as_array().ok_or(FAILED)?;
        for (key, next) in [
            ("driver", json!("codex")),
            ("displayName", json!("VaryAI")),
            ("enabled", json!(true)),
            ("environment", json!([])),
        ] {
            super::put(
                value,
                &["providerInstances".into(), "varyai".into(), key.into()],
                Some(next),
            )?;
        }
        for (key, next) in [
            ("setupMode", json!("existing")),
            ("homePath", json!(home)),
            ("shadowHomePath", json!("")),
            ("launchArgs", json!("")),
            (
                "customModels",
                json!(models
                    .iter()
                    .filter(|model| model["visibility"] != "hide")
                    .map(|model| json!({"slug":model["slug"],"name":model["display_name"]}))
                    .collect::<Vec<_>>()),
            ),
        ] {
            super::put(
                value,
                &[
                    "providerInstances".into(),
                    "varyai".into(),
                    "config".into(),
                    key.into(),
                ],
                Some(next),
            )?;
        }
        for (key, next) in [("instanceId", json!("varyai")), ("model", json!(selected))] {
            super::put(
                value,
                &["defaultModelSelection".into(), key.into()],
                Some(next),
            )?;
        }
        Ok(())
    })?;
    receipt
        .files
        .push(FileEdit::prepare(catalog_path.clone(), |value| {
            *value = catalog.clone();
            Ok(())
        })?);
    receipt.files.push(FileEdit::prepare_format(
        config_path,
        Format::Toml,
        |value| {
            value["model"] = json!(selected);
            value["model_provider"] = json!("varyai");
            value["model_catalog_json"] = json!(catalog_path);
            value["web_search"] = json!("disabled");
            super::put(
                value,
                &["model_providers".into(), "varyai".into()],
                Some(json!({
                    "name":"VaryAI", "base_url":format!("{base}/v1"), "wire_api":"responses",
                    "requires_openai_auth":false, "experimental_bearer_token":receipt.token,
                    "supports_websockets":false
                })),
            )
        },
    )?);
    receipt.files.push(settings_edit);
    Ok(())
}

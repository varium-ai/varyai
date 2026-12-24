//! T3 Code vertical plugin (Wave 3A).
//!
//! T3 Code uses an independent Codex instance, leaving existing logins intact.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::{put, t3code, FileEdit, Receipt, FAILED};
use varyai_backend::services::intent_routing::client::{aliases, menu_catalog};

use crate::shared::{config_status_for_file, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[
    &["model"],
    &["defaultModelSelection", "instanceId"],
    &["defaultModelSelection", "model"],
];

pub struct T3CodePlugin;

impl AgentPlugin for T3CodePlugin {
    fn id(&self) -> AgentId {
        AgentId::T3Code
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        let path = t3code::settings_path();
        Ok(path.parent().unwrap_or(&path).to_path_buf())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        let path = t3code::settings_path();
        let dir = path.parent().unwrap_or(&path);
        Ok(config_status_for_file(&path, dir))
    }
}

// T3 launches a separate Codex process. Preserve arbitrary existing entries
// and metadata; never replace a secret reference with a plaintext value.
fn driver_environment(settings: &Value) -> Result<Value, String> {
    use varyai_backend::services::agent_connections::{loopback, INVALID_CONFIG};
    let mut entries = match settings.pointer("/providerInstances/varyai/environment") {
        None => Vec::new(),
        Some(Value::Array(rows)) => rows.clone(),
        _ => return Err(INVALID_CONFIG.into()),
    };
    let matches = |row: &Value| {
        row["name"]
            .as_str()
            .is_some_and(|s| loopback::KEYS.contains(&s))
    };
    if entries.iter().filter(|v| matches(v)).any(|v| {
        v["sensitive"] == true
            || v["valueRedacted"] == true
            || v.get("secret").is_some()
            || !v["value"].is_string()
    }) {
        return Err(INVALID_CONFIG.into());
    }
    let value = loopback::exclusions(
        entries
            .iter()
            .filter(|v| matches(v))
            .filter_map(|v| v["value"].as_str()),
    );
    for key in loopback::KEYS {
        let mut found = false;
        for variable in entries.iter_mut().filter(|v| v["name"] == key) {
            variable["value"] = json!(value);
            found = true;
        }
        if !found {
            entries.push(json!({"name":key,"value":value,"sensitive":false}));
        }
    }
    Ok(Value::Array(entries))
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
        let visible = aliases::project_readable(&mut catalog, &mut receipt.model_map)?;
        selected = aliases::selected(&visible, &receipt.model_map, &receipt.model)
            .ok_or(FAILED)?
            .to_owned();
        receipt.visible_models = Some(visible);
        let models = catalog["models"].as_array().ok_or(FAILED)?;
        for (key, next) in [
            ("driver", json!("codex")),
            ("displayName", json!("VaryAI")),
            ("enabled", json!(true)),
            ("environment", driver_environment(value)?),
        ] {
            put(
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
            put(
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
            put(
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
            put(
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

impl ClientIntegrationAdapter for T3CodePlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let catalog = menu_catalog(ctx.menu, "")?;
        project(
            &t3code::settings_path(),
            &catalog,
            ctx.base_url,
            ctx.receipt,
        )
    }
}

impl DefaultModelAdapter for T3CodePlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = t3code::settings_path();
        let value = read_config_object(&path, Format::Json)?;
        model_string(value.pointer("/defaultModelSelection/model"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{json, Value};
    use varyai_backend::services::agent_connections::document::Format;
    use varyai_backend::services::agent_connections::{read, Manager, Receipt, FAILED};

    use super::project;

    #[test]
    fn t3code_projects_an_isolated_provider_and_restores_only_owned_fields() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let settings = dir.path().join("userdata/settings.json");
        std::fs::create_dir_all(settings.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
        let original = json!({"providerInstances":{"personal":{"driver":"codex","config":{"homePath":"/synthetic/personal"}}},"defaultModelSelection":{"instanceId":"personal","model":"native-model"},"theme":"dark"});
        std::fs::write(&settings, original.to_string()).map_err(|_| FAILED)?;
        let mut receipt = Receipt {
            app: "t3code".into(),
            token: "synthetic-local-token".into(),
            model: "vary-provider/example".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        };
        project(
            &settings,
            &json!({"models":[{"slug":"vary-provider/example","display_name":"Example"}]}),
            "http://127.0.0.1:1/connections/t3code",
            &mut receipt,
        )?;
        assert!(!settings
            .parent()
            .ok_or(FAILED)?
            .join("varyai-codex")
            .exists());
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        manager.install(receipt)?;
        let installed: serde_json::Value =
            serde_json::from_str(&read(&settings)?.ok_or(FAILED)?).map_err(|_| FAILED)?;
        assert_eq!(
            installed["providerInstances"]["personal"],
            original["providerInstances"]["personal"]
        );
        assert_eq!(installed["providerInstances"]["varyai"]["driver"], "codex");
        assert_eq!(
            installed["providerInstances"]["varyai"]["config"]["setupMode"],
            "existing"
        );
        assert_eq!(
            installed["providerInstances"]["varyai"]["config"]["customModels"][0]["slug"],
            "Example"
        );
        assert_eq!(
            installed["defaultModelSelection"],
            json!({"instanceId":"varyai","model":"Example"})
        );
        assert_eq!(
            installed["providerInstances"]["varyai"]["config"]["customModels"][0]["name"],
            "Example"
        );
        let home = std::path::PathBuf::from(
            installed["providerInstances"]["varyai"]["config"]["homePath"]
                .as_str()
                .ok_or(FAILED)?,
        );
        let config: toml::Value = read(&home.join("config.toml"))?
            .ok_or(FAILED)?
            .parse()
            .map_err(|_| FAILED)?;
        assert_eq!(config["model"].as_str(), Some("Example"));
        let catalog: Value = serde_json::from_str(&read(&home.join("models.json"))?.ok_or(FAILED)?)
            .map_err(|_| FAILED)?;
        assert_eq!(catalog["models"][0]["description"], "Example");
        assert!(
            catalog["models"]
                .as_array()
                .ok_or(FAILED)?
                .iter()
                .any(|model| model["slug"] == "vary-provider/example"
                    && model["visibility"] == "hide")
        );
        assert_eq!(
            config["model_providers"]["varyai"]["base_url"].as_str(),
            Some("http://127.0.0.1:1/connections/t3code/v1")
        );
        assert_eq!(
            config["model_providers"]["varyai"]["experimental_bearer_token"].as_str(),
            Some("synthetic-local-token")
        );
        assert_eq!(
            config["model_providers"]["varyai"]["requires_openai_auth"].as_bool(),
            Some(false)
        );
        assert!(!home.join("auth.json").exists());
        let mut edited = installed;
        edited["theme"] = json!("light");
        std::fs::write(&settings, edited.to_string()).map_err(|_| FAILED)?;
        manager.disconnect("t3code")?;
        let restored: serde_json::Value =
            serde_json::from_str(&read(&settings)?.ok_or(FAILED)?).map_err(|_| FAILED)?;
        assert_eq!(restored["providerInstances"], original["providerInstances"]);
        assert_eq!(
            restored["defaultModelSelection"],
            original["defaultModelSelection"]
        );
        assert_eq!(restored["theme"], "light");
        assert!(!home.join("config.toml").exists());
        assert!(!home.join("models.json").exists());
        Ok(())
    }

    #[test]
    fn t3code_does_not_replace_opaque_proxy_exceptions() {
        for row in [
            json!({"name":"NO_PROXY","valueRedacted":true}),
            json!({"name":"no_proxy","secret":{"type":"local"}}),
            json!({"name":"NO_PROXY","value":false}),
        ] {
            let settings = json!({"providerInstances":{"varyai":{"environment":[row]}}});
            assert!(super::driver_environment(&settings).is_err());
        }
    }

    #[test]
    fn t3code_replaces_an_existing_varyai_provider_and_restores_it() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let settings = dir.path().join("settings.json");
        let source = r#"{"providerInstances":{"varyai":{"driver":"claude","environment":[{"name":"NO_PROXY","value":"example.invalid"},{"name":"KEEP","value":"unchanged"}]}}}"#;
        std::fs::write(&settings, source).map_err(|_| FAILED)?;
        let mut receipt = Receipt {
            app: "t3code".into(),
            token: "synthetic-local-token".into(),
            model: "example".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        };
        project(
            &settings,
            &json!({"models":[{"slug":"example","display_name":"Synthetic model"}]}),
            "http://127.0.0.1:1/connections/t3code",
            &mut receipt,
        )?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        manager.install(receipt)?;
        let applied = Format::Json.parse(read(&settings)?.as_deref())?;
        assert_eq!(applied["providerInstances"]["varyai"]["driver"], "codex");
        assert_eq!(applied["defaultModelSelection"]["model"], "Synthetic-model");
        let env = applied["providerInstances"]["varyai"]["environment"]
            .as_array()
            .ok_or(FAILED)?;
        assert!(env
            .iter()
            .any(|v| v["name"] == "KEEP" && v["value"] == "unchanged"));
        for name in ["NO_PROXY", "no_proxy"] {
            let value = env
                .iter()
                .find(|v| v["name"] == name)
                .and_then(|v| v["value"].as_str())
                .ok_or(FAILED)?;
            for host in ["127.0.0.1", "localhost", "::1", "example.invalid"] {
                assert!(value.split(',').any(|v| v == host));
            }
        }
        manager.disconnect("t3code")?;
        assert_eq!(read(&settings)?.as_deref(), Some(source));
        Ok(())
    }
}

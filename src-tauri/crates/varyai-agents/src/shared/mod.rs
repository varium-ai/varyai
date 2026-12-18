//! Reusable composition primitives for standard file-based Agent plugins.

pub mod projections;
pub mod reasoning;

use std::path::{Path, PathBuf};

use serde_json::Value;
use varyai_backend::config::{self, ConfigStatus};
use varyai_backend::services::agent_clients;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::{read, FAILED};

/// Build a [`ConfigStatus`] reporting whether `config_file` exists while pointing at `display_dir`.
pub fn config_status_for_file(config_file: &Path, display_dir: &Path) -> ConfigStatus {
    ConfigStatus {
        exists: config_file.exists(),
        path: display_dir.to_string_lossy().into_owned(),
    }
}

/// Build a [`ConfigStatus`] for a directory or subpath rooted under the user's home directory.
pub fn home_subpath_status(rel: &str) -> ConfigStatus {
    let path = config::get_home_dir().join(rel);
    ConfigStatus {
        exists: path.exists(),
        path: path.to_string_lossy().into_owned(),
    }
}

/// Resolve the parent config directory for an `agent_clients`-backed Agent.
pub fn agent_client_config_dir(app: &str) -> Result<PathBuf, String> {
    let path = agent_clients::config_path(app).map_err(|e| e.to_string())?;
    Ok(path.parent().unwrap_or(&path).to_path_buf())
}

/// Observe the config status for an `agent_clients`-backed Agent.
pub fn agent_client_config_status(app: &str) -> Result<ConfigStatus, String> {
    let path = agent_clients::config_path(app).map_err(|e| e.to_string())?;
    let dir = path.parent().unwrap_or(&path);
    Ok(config_status_for_file(&path, dir))
}

/// Parse a native client config file as a JSON object using its declared [`Format`].
pub fn read_config_object(path: &Path, format: Format) -> Result<Value, String> {
    let value = format.parse(read(path)?.as_deref())?;
    if !value.is_object() {
        return Err(FAILED.into());
    }
    Ok(value)
}

/// Traverse a nested JSON object field path, failing closed on non-object intermediates.
pub fn object_field<'a>(value: &'a Value, path: &[&str]) -> Result<Option<&'a Value>, String> {
    let mut node = value;
    for key in path {
        if node.is_null() {
            return Ok(None);
        }
        let Some(next) = node.as_object().ok_or(FAILED)?.get(*key) else {
            return Ok(None);
        };
        node = next;
    }
    Ok(Some(node))
}

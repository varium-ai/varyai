//! Reusable composition primitives for standard file-based Agent plugins.

use std::path::Path;

use serde_json::Value;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::{read, FAILED};

/// Parse a native client config file as a JSON object using its declared [`Format`].
pub fn read_config_object(path: &Path, format: Format) -> Result<Value, String> {
    let value = format.parse(read(path)?.as_deref())?;
    if !value.is_object() {
        return Err(FAILED.into());
    }
    Ok(value)
}

//! Reusable composition primitives for standard file-based Agent plugins.

pub mod projections;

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

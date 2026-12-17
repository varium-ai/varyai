//! Shared ProfileBundle serialization DTOs and session lock-slot retained in
//! `varyai-backend` for `services::profile` and `store::AppState`.
//!
//! All capture/preview/apply/undo orchestration lives in `varyai-ops::services::profile_bundle`.

use crate::app_config::AppType;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    any::Any,
    sync::{Mutex, MutexGuard},
};

// Reserved selection marker for the shared menu, independent of client scopes.
pub const BUNDLE_SCOPE: &str = "bundle";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedConnection {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySelection {
    pub mcp: Option<Vec<String>>,
    pub skills: Option<Vec<String>>,
    pub prompts: Option<Vec<String>>,
    pub instructions: Option<String>,
    #[serde(default)]
    pub templates: Option<Vec<crate::services::pi_prompt_files::PiPromptTemplate>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSelection {
    pub app: AppType,
    pub provider_id: String,
    /// Only model selectors, never credentials or complete provider settings.
    pub models: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<SharedConnection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<ProviderModels>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "native_snapshot"
    )]
    pub native_models: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<LibrarySelection>,
}

// A stored null means restore the native default; a missing field is a legacy
// bundle that did not capture this setting and must leave it untouched.
fn native_snapshot<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModels {
    pub id: String,
    pub models: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileBundle {
    pub selections: Vec<ProfileSelection>,
}

#[derive(Default)]
pub struct ProfileBundleState {
    pub operation: Mutex<()>,
    pub undo: Mutex<Option<Box<dyn Any + Send>>>,
}

impl ProfileBundleState {
    pub fn lock_operation(&self) -> MutexGuard<'_, ()> {
        match self.operation.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                // An interrupted profile operation may leave the previous undo record stale.
                self.operation.clear_poison();
                let mut undo = match self.undo.lock() {
                    Ok(guard) => guard,
                    Err(undo_poisoned) => {
                        self.undo.clear_poison();
                        undo_poisoned.into_inner()
                    }
                };
                *undo = None;
                poisoned.into_inner()
            }
        }
    }

    pub fn lock_undo(&self) -> MutexGuard<'_, Option<Box<dyn Any + Send>>> {
        match self.undo.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                // Discard a poisoned undo snapshot rather than blocking subsequent profile operations.
                self.undo.clear_poison();
                let mut guard = poisoned.into_inner();
                *guard = None;
                guard
            }
        }
    }
}

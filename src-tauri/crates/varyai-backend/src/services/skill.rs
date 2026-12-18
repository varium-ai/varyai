//! Shared DTOs and live-sync hook for Skills management.
//!
//! The full `SkillService` engine lives in `varyai_ops::services::skill`.

use crate::app_config::AppType;
use crate::database::Database;
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

type SyncToAppFn = fn(&Arc<Database>, &AppType) -> Result<()>;

static SYNC_TO_APP_HANDLER: OnceLock<SyncToAppFn> = OnceLock::new();

/// Register the `SkillService::sync_to_app` implementation from `varyai-ops`
/// during application startup.
pub fn register_sync_to_app_handler(handler: SyncToAppFn) {
    let _ = SYNC_TO_APP_HANDLER.set(handler);
}

/// Invoke the registered skill live-sync handler (no-op when unregistered).
pub fn sync_to_app_hook(db: &Arc<Database>, app: &AppType) -> Result<()> {
    match SYNC_TO_APP_HANDLER.get() {
        Some(handler) => handler(db, app),
        None => Ok(()),
    }
}

/// Skill synchronization mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncMethod {
    #[default]
    Auto,
    Symlink,
    Copy,
}

/// Skill SSOT storage location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkillStorageLocation {
    #[default]
    CcSwitch,
    Unified,
}

/// Discoverable skill from a configured repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverableSkill {
    pub key: String,
    pub name: String,
    pub description: String,
    pub directory: String,
    #[serde(rename = "readmeUrl")]
    pub readme_url: Option<String>,
    #[serde(rename = "repoOwner")]
    pub repo_owner: String,
    #[serde(rename = "repoName")]
    pub repo_name: String,
    #[serde(rename = "repoBranch")]
    pub repo_branch: String,
}

/// Legacy compatible skill descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub key: String,
    pub name: String,
    pub description: String,
    pub directory: String,
    #[serde(rename = "readmeUrl")]
    pub readme_url: Option<String>,
    pub installed: bool,
    #[serde(rename = "repoOwner")]
    pub repo_owner: Option<String>,
    #[serde(rename = "repoName")]
    pub repo_name: Option<String>,
    #[serde(rename = "repoBranch")]
    pub repo_branch: Option<String>,
}

/// Configured GitHub skill repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRepo {
    pub owner: String,
    pub name: String,
    pub branch: String,
    pub enabled: bool,
}

/// Legacy skill installation status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillState {
    pub installed: bool,
    #[serde(rename = "installedAt")]
    pub installed_at: DateTime<Utc>,
}

/// Persistent skill store (repository configuration).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillStore {
    pub skills: HashMap<String, SkillState>,
    pub repos: Vec<SkillRepo>,
}

impl Default for SkillStore {
    fn default() -> Self {
        SkillStore {
            skills: HashMap::new(),
            repos: vec![
                SkillRepo {
                    owner: "anthropics".to_string(),
                    name: "skills".to_string(),
                    branch: "main".to_string(),
                    enabled: true,
                },
                SkillRepo {
                    owner: "ComposioHQ".to_string(),
                    name: "awesome-claude-skills".to_string(),
                    branch: "master".to_string(),
                    enabled: true,
                },
                SkillRepo {
                    owner: "cexll".to_string(),
                    name: "myclaude".to_string(),
                    branch: "master".to_string(),
                    enabled: true,
                },
                SkillRepo {
                    owner: "JimLiu".to_string(),
                    name: "baoyu-skills".to_string(),
                    branch: "main".to_string(),
                    enabled: true,
                },
            ],
        }
    }
}

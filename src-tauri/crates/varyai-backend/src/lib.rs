//! Core VaryAI backend: storage, proxy runtime, security/DLP engine, intent
//! routing, session history, provider/client configuration, and OS discovery.
//!
//! Separated from the top-level `varyai` Tauri shell crate so editing Tauri
//! commands, tray, window, or startup code does not recompile the backend.

#![allow(dead_code, clippy::result_unit_err)]

pub use varyai_agent_configs;
pub use varyai_agent_configs::{
    error, gemini_config, hermes_config, openclaw_config, pi_config, qoder_config, workbuddy_config,
};
pub use varyai_agent_spec;

pub mod agent_plugin;
pub mod app_config;
pub mod app_store;
pub mod auto_launch;
pub mod claude_desktop_config;
pub mod claude_mcp;
pub mod claude_plugin;
pub mod codex_client;
pub mod codex_config;
pub mod codex_rollout;
pub mod codex_state_db;
pub mod config;
pub mod database;
pub mod gemini_mcp;
pub mod grok_config;
pub mod init_status;
pub mod log_redaction;
pub mod mcp;
pub mod misc_commands;
pub mod model_capabilities;
pub mod oauth_state;
pub mod opencode_config;
pub mod panic_hook;
pub mod prompt;
pub mod prompt_files;
pub mod provider;
pub mod proxy;
pub mod security_events;
pub mod services;
pub mod session_manager;
pub mod settings;
pub mod star_invitation;
pub mod startup;
pub mod storage_setup;
pub mod store;
pub mod tool_risk_events;
pub mod tray_hooks;
pub mod usage_events;
pub mod usage_script;

/// Backend-accessible subset of `commands::*` (OS discovery + OAuth state) so
/// internal backend modules stay decoupled from the top-level Tauri command shell.
pub mod commands {
    #[allow(unused_imports)]
    pub use crate::misc_commands as misc;
    #[allow(unused_imports)]
    pub use crate::misc_commands::*;
    #[allow(unused_imports)]
    pub use crate::oauth_state::*;
}

pub use app_config::{AppType, InstalledSkill, McpApps, McpServer, MultiAppConfig, SkillApps};
pub use codex_config::{
    extract_codex_experimental_bearer_token, get_codex_auth_path, get_codex_config_path,
    read_codex_live_settings, write_codex_live_atomic,
};
pub use config::{get_claude_mcp_path, get_claude_settings_path, read_json_file};
pub use database::{Database, Profile};
pub use error::AppError;
pub use grok_config::get_grok_config_path;
pub use log_redaction::{
    redact_known_secrets, redact_known_secrets_strict, redact_url_for_log,
    redact_url_for_log_with_secrets, redact_url_origin_for_log, url_for_log,
    url_for_log_with_secrets, RedactedUrl,
};
pub use mcp::{
    import_from_claude, import_from_codex, import_from_gemini, import_from_grokbuild,
    remove_server_from_claude, remove_server_from_codex, remove_server_from_gemini,
    remove_server_from_grokbuild, sync_enabled_to_claude, sync_enabled_to_codex,
    sync_enabled_to_gemini, sync_single_server_to_claude, sync_single_server_to_codex,
    sync_single_server_to_gemini, sync_single_server_to_grokbuild,
};
pub use prompt::Prompt;
pub use provider::{Provider, ProviderMeta};
pub use services::{
    profile::{ProfilePayload, ProfileScope},
    profile_bundle::ProfileBundleService,
    provider::reapply_current_codex_official_live,
    skill::{migrate_skills_to_ssot, ImportSkillSelection},
    ConfigService, McpService, ProviderService, ProxyService, SkillService,
};
pub use settings::{update_settings, AppSettings};
pub use startup::{
    enabled_proxy_apps_on_startup, restore_proxy_state_on_startup, shared_connections_need_resume,
    startup_agent_eligible, PROXY_STARTUP_APP_TYPES,
};
pub use store::AppState;

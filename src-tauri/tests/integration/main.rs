// Consolidated integration test harness to avoid linking 13 separate static
// copies of cc_switch_lib on every `cargo test` invocation.
mod support;

mod app_config_load;
mod app_type_parse;
mod deeplink_import;
mod hermes_roundtrip;
mod import_export_sync;
mod mcp_commands;
mod profile_bundle;
mod profile_roundtrip;
mod prompt_live_sync;
mod provider_commands;
mod provider_service;
mod proxy_commands;
mod skill_sync;

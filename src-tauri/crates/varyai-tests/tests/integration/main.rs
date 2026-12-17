// Consolidated integration test harness to avoid linking 13 separate static
// copies of cc_switch_lib on every `cargo test` invocation.
mod support;

mod agent_conformance;
mod agent_spec_parity;
mod app_config_load;
mod app_type_parse;
mod hermes_roundtrip;
mod import_export_sync;
mod profile_bundle;
mod profile_roundtrip;
mod provider_commands;
mod provider_service;
mod proxy_commands;

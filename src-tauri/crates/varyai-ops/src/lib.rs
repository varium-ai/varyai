//! Operational desktop services, sync transports, session usage importers,
//! deeplink import, rewards/checkins, diagnostics, and telemetry.
//!
//! Separated from `varyai-backend` so operational features compile in parallel
//! with `varyai-session-history` and `varyai-backend` codegen, and keep fast
//! standalone incremental + unit-test loops.

#![allow(dead_code)]

pub mod codex_history_migration;
pub mod deeplink;
pub mod misc_commands;
pub mod services;
pub mod session_manager;
pub mod telemetry;

pub use deeplink::{import_provider_from_deeplink, parse_deeplink_url, DeepLinkImportRequest};
pub use services::{
    profile::ProfileService,
    profile_bundle::ProfileBundleService,
    skill::{migrate_skills_to_ssot, ImportSkillSelection, SkillService},
    EndpointLatency, PromptService, SpeedtestService,
};

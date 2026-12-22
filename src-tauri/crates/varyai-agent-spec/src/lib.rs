//! Canonical Agent identity, capabilities, cross-platform descriptors,
//! flat-JSON flag maps, and sanitized plugin error types.
//!
//! This crate intentionally carries zero heavy runtime dependencies so core
//! crates (`varyai-dlp-core`, `varyai-tool-risk-core`, `varyai-proxy-core`,
//! `varyai-backend`, `varyai-session-history`) and the renderer manifest IPC
//! can share one authoritative Agent catalog.

mod agents;
mod error;
mod flags;
mod id;
mod manifest;
mod security;

pub use agents::{all_specs, spec_by_id, SPECS};
pub use error::{PluginError, PluginErrorKind, UnknownAgentIdError};
pub use flags::{AgentFlags, AgentMap};
pub use id::{AgentId, AgentLifecycle};
pub use manifest::{
    AgentCapabilities, AgentManifest, AgentSpec, ConfigWriteMode, ConnectionSpec,
    DesktopIdentitySpec, DesktopProfileRoot, EnvConflictKeyword, GatewayProfileSpec,
    IntegrationKind, LegacyJsonUpgrade, ModelControlMode, TrashEffectKind,
};
pub use security::{
    ClientSessionPolicy, ReportToolSchema, RuntimeNoticePolicy, SecurityAuditSpec,
    SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule, ToolRiskSchemaEntry, ToolRiskSupport,
    ToolSemanticKind,
};

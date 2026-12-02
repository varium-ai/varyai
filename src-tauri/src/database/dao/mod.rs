//! Data Access Object layer
//!
//! Database access operations for each domain

pub mod connection_presets;
pub mod failover;
pub(crate) mod intent_routing;
pub mod mcp;
pub mod profiles;
pub mod prompts;
pub mod providers;
pub mod providers_seed;
pub mod proxy;
pub(crate) mod routing_upstreams;
pub mod security;
pub mod security_events;
pub mod settings;
pub mod skills;
pub mod stream_check;
pub mod tool_risk;
pub mod universal_providers;
pub mod usage_rollup;

// 所有 DAO 方法都通过 Database impl 提供，无需单独导出
// 导出 FailoverQueueItem / Profile 供外部使用
pub use connection_presets::ConnectionPreset;
pub use failover::FailoverQueueItem;
pub use profiles::{Profile, MAX_PROFILE_NAME_LEN};
pub use security::{
    AuditBatchOutcome, AuditLogEvent, AuditLogFilter, AuditLogPageResult, AuditLogRecord,
    AuditRowTarget, AuditWrite, AuditWriteReceipt, CustomSecurityRule, SecurityAuditSettings,
};
pub use security_events::{
    SecurityEvent, SecurityEventError, SecurityEventFilter, SecurityEventPage, SecurityEventRecord,
    SecurityEventResult, SecurityEventRiskLevel, SecurityEventSummary, SecurityEventToolVerdict,
    SecurityEventType, SecurityEventView, SecurityEventsClearResult,
};
pub use tool_risk::{
    ToolRiskActor, ToolRiskAuditStatus, ToolRiskChangeKind, ToolRiskEventInput,
    ToolRiskEventRecord, ToolRiskPolicyChange, ToolRiskSettings, ToolRiskStoredAuditStatus,
    ToolRiskWriteReceipt,
};

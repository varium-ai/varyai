//! Tool-call risk detection services.
//!
//! Semantic adapters, built-in detectors, declarative rules and versioned snapshots.
//! Never execute observed input or read sensitive targets to validate a finding.

pub mod response_parser;
pub mod sanitize;
pub mod service;
pub mod worker;

#[allow(unused_imports)]
pub use varyai_tool_risk_core::{
    adapters, builtin, classifier, command_semantics, detectors, download_semantics, engine,
    patterns, runtime, shell, transfer_semantics, types,
};

#[allow(unused_imports)]
pub use types::{
    ConditionOp, LocalReview, OperationType, RiskCategory, RuleCondition, RuleOrigin, RuleSelector,
    RuleTarget, RuleValidationError, Severity, ToolRiskRule,
};

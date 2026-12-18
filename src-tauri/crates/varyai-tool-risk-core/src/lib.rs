//! Pure tool-call observation types, semantic adapters, risk rules, detectors,
//! classifier, evaluation engine, and versioned runtime snapshots.

pub mod adapters;
pub mod builtin;
pub mod classifier;
pub mod command_semantics;
pub mod detectors;
pub mod download_semantics;
pub mod engine;
pub mod observation_types;
pub mod parsers;
pub mod patterns;
pub mod runtime;
pub mod shell;
pub mod stream;
pub mod transfer_semantics;
pub mod types;

#[allow(unused_imports)]
pub use types::{
    ConditionOp, LocalReview, OperationType, RiskCategory, RuleCondition, RuleOrigin, RuleSelector,
    RuleTarget, RuleValidationError, Severity, ToolRiskRule,
};

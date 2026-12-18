//! Core tool-risk configuration lock, runtime publication, and generation-scoped
//! event persistence shared between the proxy worker and `varyai-ops` CRUD.

use serde::Serialize;
use std::sync::Mutex;

use super::runtime::{publish_tool_risk_runtime, ToolRiskRuntime};
use crate::database::{
    Database, ToolRiskActor, ToolRiskAuditStatus, ToolRiskSettings, ToolRiskWriteReceipt,
};
use crate::error::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRiskMutationReceipt<T> {
    pub value: T,
    pub persisted_policy_version: u64,
    pub audit_status: ToolRiskAuditStatus,
    pub runtime_status: ToolRiskRuntimeStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolRiskRuntimeStatus {
    Applied,
    ApplyFailed,
}

impl<T> ToolRiskMutationReceipt<T> {
    pub fn map_value<U>(self, value: U) -> ToolRiskMutationReceipt<U> {
        ToolRiskMutationReceipt {
            value,
            persisted_policy_version: self.persisted_policy_version,
            audit_status: self.audit_status,
            runtime_status: self.runtime_status,
        }
    }
}

static CONFIGURATION_LOCK: Mutex<()> = Mutex::new(());

pub fn persist_events_for_generation(
    db: &Database,
    events: &[crate::database::ToolRiskEventInput],
    generation: u64,
) -> Result<usize, AppError> {
    let _guard = CONFIGURATION_LOCK
        .lock()
        .map_err(|_| AppError::Database("Tool-risk configuration lock unavailable".into()))?;
    if !super::runtime::collection_enabled()
        || super::runtime::collection_generation() != generation
    {
        return Ok(0);
    }
    db.insert_current_tool_risk_events_batch(events)
}

pub fn reload_locked_with_publisher(
    db: &Database,
    publisher: &mut impl FnMut(ToolRiskRuntime) -> bool,
) -> Result<(), String> {
    let (settings, rules, command_lists) = match db.get_tool_risk_configuration_snapshot() {
        Ok(configuration) => configuration,
        Err(_) => {
            publisher(ToolRiskRuntime::default());
            return Err("工具风险配置读取失败，采集已关闭".into());
        }
    };
    if rules.iter().any(|rule| rule.validate().is_err())
        || command_lists.iter().any(|entry| entry.validate().is_err())
    {
        publisher(ToolRiskRuntime::default());
        return Err("工具风险规则定义无效".into());
    }
    if !publisher(ToolRiskRuntime {
        enabled: settings.enabled,
        policy_version: settings.policy_version,
        rules,
        command_lists,
    }) {
        return Err("工具风险运行时发布失败，采集已关闭".into());
    }
    Ok(())
}

pub fn reload_runtime(db: &Database) -> Result<(), String> {
    let _guard = CONFIGURATION_LOCK
        .lock()
        .map_err(|_| "工具风险配置锁不可用".to_string())?;
    reload_locked_with_publisher(db, &mut publish_tool_risk_runtime)
}

pub fn mutate<T>(
    db: &Database,
    action: impl FnOnce() -> Result<ToolRiskWriteReceipt<T>, AppError>,
) -> Result<ToolRiskMutationReceipt<T>, String> {
    mutate_with_publisher(db, action, publish_tool_risk_runtime)
}

pub fn mutate_with_publisher<T>(
    db: &Database,
    action: impl FnOnce() -> Result<ToolRiskWriteReceipt<T>, AppError>,
    mut publisher: impl FnMut(ToolRiskRuntime) -> bool,
) -> Result<ToolRiskMutationReceipt<T>, String> {
    let _guard = CONFIGURATION_LOCK
        .lock()
        .map_err(|_| "工具风险配置锁不可用".to_string())?;

    let receipt = action().map_err(|error| match error {
        AppError::Database(code)
            if matches!(
                code.as_str(),
                "tool_risk_builtin_duplicate"
                    | "tool_risk_risk_severity_required"
                    | "tool_risk_command_list_duplicate"
                    | "tool_risk_command_list_conflict"
                    | "tool_risk_command_list_limit"
            ) =>
        {
            code
        }
        _ => "工具风险配置保存失败，请刷新后重试".to_string(),
    })?;
    let runtime_status = match reload_locked_with_publisher(db, &mut publisher) {
        Ok(()) => ToolRiskRuntimeStatus::Applied,
        Err(_) => {
            log::warn!("[ToolRisk] apply_failed");
            ToolRiskRuntimeStatus::ApplyFailed
        }
    };
    Ok(ToolRiskMutationReceipt {
        value: receipt.value,
        persisted_policy_version: receipt.persisted_policy_version,
        audit_status: receipt.audit_status,
        runtime_status,
    })
}

pub fn update_settings(
    db: &Database,
    settings: &ToolRiskSettings,
) -> Result<ToolRiskMutationReceipt<()>, String> {
    mutate(db, || {
        db.save_tool_risk_settings_with_actor(settings, ToolRiskActor::LocalUi)
    })
}

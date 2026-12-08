//! 数据库模块 - SQLite 数据持久化
//!
//! 此模块提供应用的核心数据存储功能，包括：
//! - 供应商配置管理
//! - MCP 服务器配置
//! - 提示词管理
//! - Skills 管理
//! - 通用设置存储
//!
//! ## 架构设计
//!
//! ```text
//! database/
//! ├── mod.rs        - Database 结构体 + 初始化
//! ├── schema.rs     - 表结构定义 + Schema 迁移
//! ├── backup.rs     - SQL 导入导出 + 快照备份
//! ├── migration.rs  - JSON → SQLite 数据迁移
//! └── dao/          - 数据访问对象
//!     ├── providers.rs
//!     ├── mcp.rs
//!     ├── prompts.rs
//!     ├── skills.rs
//!     └── settings.rs
//! ```

pub(crate) mod backup;
mod dao;
mod migration;
mod native;
mod native_recovery;
mod schema;
mod storage;

#[cfg(test)]
mod native_tests;

#[cfg(test)]
mod split_storage_tests;

#[cfg(test)]
mod upstream_compat_tests;

#[cfg(test)]
mod extension_compat_tests;

#[cfg(test)]
mod routing_upstreams_compat_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod migration_v22_tests;

#[cfg(test)]
mod migration_v23_tests;

#[cfg(test)]
mod migration_v24_tests;

// DAO 类型导出供外部使用
pub(crate) use dao::providers_seed::{
    is_official_seed_id, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID,
    GROKBUILD_OFFICIAL_PROVIDER_ID,
};
pub(crate) use dao::proxy::{
    validate_cost_multiplier, validate_pricing_source, PRICING_SOURCE_REQUEST,
    PRICING_SOURCE_RESPONSE,
};
#[allow(unused_imports)]
pub use dao::{
    AuditBatchOutcome, AuditLogEvent, AuditLogFilter, AuditLogPageResult, AuditLogRecord,
    AuditRowTarget, AuditWrite, AuditWriteReceipt, ConnectionPreset, CustomSecurityRule,
    FailoverQueueItem, Profile, SecurityAuditSettings, SecurityEvent, SecurityEventError,
    SecurityEventFilter, SecurityEventPage, SecurityEventRecord, SecurityEventResult,
    SecurityEventRiskLevel, SecurityEventSummary, SecurityEventToolVerdict, SecurityEventType,
    SecurityEventView, SecurityEventsClearResult, ToolRiskActor, ToolRiskAuditStatus,
    ToolRiskChangeKind, ToolRiskEventInput, ToolRiskEventRecord, ToolRiskPolicyChange,
    ToolRiskSettings, ToolRiskStoredAuditStatus, ToolRiskWriteReceipt, MAX_PROFILE_NAME_LEN,
};

use crate::config::get_app_config_dir;
use crate::error::AppError;
use rusqlite::{hooks::Action, Connection};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

// DAO 方法通过 impl Database 提供，无需额外导出

/// Historical monolithic format, used only to upgrade/import portable backups.
/// New Vary features must increment EXTENSION_SCHEMA_VERSION, never this value.
pub(crate) const SCHEMA_VERSION: i32 = 24;
/// Released CC Switch v4.0.21 schema; never follow unreleased main migrations.
pub(crate) const SHARED_SCHEMA_VERSION: i32 = 23;
pub(crate) const EXTENSION_SCHEMA_VERSION: i32 = 11;
pub(crate) const NATIVE_MAIN_SCHEMA_VERSION: i32 = 25;
pub(crate) const NATIVE_EXTENSION_SCHEMA_VERSION: i32 = 11;

/// 安全地序列化 JSON，避免 unwrap panic
pub(crate) fn to_json_string<T: Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value)
        .map_err(|e| AppError::Config(format!("JSON serialization failed: {e}")))
}

/// 安全地获取 Mutex 锁，避免 unwrap panic
macro_rules! lock_conn {
    ($mutex:expr) => {
        $mutex
            .lock()
            .map_err(|e| AppError::Database(format!("Mutex lock failed: {}", e)))?
    };
}

// 导出宏供子模块使用
pub(crate) use lock_conn;

/// 数据库连接封装
///
/// 使用 Mutex 包装 Connection 以支持在多线程环境（如 Tauri State）中共享。
/// rusqlite::Connection 本身不是 Sync 的，因此需要这层包装。
pub struct Database {
    pub(crate) conn: Mutex<Connection>,
    /// Absent only for historical in-memory fixtures. Live storage uses two files.
    pub(crate) extension_conn: Option<Mutex<Connection>>,
    /// In-process epoch for immutable routing snapshots; not a storage schema field.
    pub(crate) routing_generation: AtomicU64,
}

/// Startup recovery needs to distinguish public and Vary extension versions.
pub struct UnsupportedDatabaseVersion {
    pub path: std::path::PathBuf,
    pub version: i32,
    pub supported_version: i32,
}

fn register_db_change_hook(conn: &Connection) {
    conn.update_hook(Some(
        |action: Action, _database: &str, table: &str, _row_id: i64| match action {
            Action::SQLITE_INSERT | Action::SQLITE_UPDATE | Action::SQLITE_DELETE => {
                crate::services::webdav_auto_sync::notify_db_changed(table);
                crate::services::s3_auto_sync::notify_db_changed(table);
            }
            _ => {}
        },
    ));
}

impl Database {
    pub(crate) fn routing_generation(&self) -> u64 {
        self.routing_generation.load(Ordering::Acquire)
    }

    pub(crate) fn invalidate_routing_resources(&self) {
        self.routing_generation.fetch_add(1, Ordering::Release);
    }

    /// 初始化数据库连接并创建表
    ///
    /// Native files live under the independent VaryAI data root.
    pub fn init() -> Result<Self, AppError> {
        let db_path = get_app_config_dir().join("varyai.db");
        let db = Self::init_native_at(&db_path)?;
        if let Err(e) = db.ensure_incremental_auto_vacuum() {
            log::warn!("Failed to ensure incremental auto-vacuum: {e}");
        }
        db.ensure_model_pricing_seeded()?;
        if let Err(e) = crate::services::model_pricing::sync_local_model_pricing(&db) {
            log::warn!("Failed to sync local model pricing file: {e}");
        }
        if let Err(e) = db.repair_intent_cache_inclusive_proxy_logs() {
            log::warn!("Failed to repair cache-inclusive proxy logs: {e}");
        }

        // Startup cleanup: prune old logs and reclaim space
        if let Err(e) = db.cleanup_old_stream_check_logs(7) {
            log::warn!("Startup stream_check_logs cleanup failed: {e}");
        }
        if let Err(e) = db.rollup_and_prune(30) {
            log::warn!("Startup rollup_and_prune failed: {e}");
        }
        // Reclaim disk space after cleanup
        {
            let conn = lock_conn!(db.conn);
            if let Err(e) = Self::incremental_vacuum_on_conn(&conn) {
                log::warn!("Startup incremental vacuum failed: {e}");
            }
        }

        Ok(db)
    }

    /// Read-only startup preflight for both independently versioned files.
    /// Historical Vary monolithic versions are recognized by their schema.
    pub fn stored_user_version_exceeds_supported(
        db_path: &std::path::Path,
    ) -> Result<Option<UnsupportedDatabaseVersion>, AppError> {
        if db_path.exists() {
            let conn =
                Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let version = Self::get_user_version(&conn)?;
            let supported = if Self::is_native_connection(&conn)? {
                NATIVE_MAIN_SCHEMA_VERSION
            } else {
                SHARED_SCHEMA_VERSION
            };
            if version > supported && !Self::is_legacy_vary_database(&conn)? {
                return Ok(Some(UnsupportedDatabaseVersion {
                    path: db_path.to_path_buf(),
                    version,
                    supported_version: supported,
                }));
            }
        }
        let extension_path = Self::extension_path(db_path);
        if extension_path.exists() {
            let conn = Connection::open_with_flags(
                &extension_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            let version = Self::get_user_version(&conn)?;
            let supported = if Self::is_native_connection(&conn)? {
                NATIVE_EXTENSION_SCHEMA_VERSION
            } else {
                EXTENSION_SCHEMA_VERSION
            };
            if version > supported {
                return Ok(Some(UnsupportedDatabaseVersion {
                    path: extension_path,
                    version,
                    supported_version: supported,
                }));
            }
        }
        Ok(None)
    }

    /// Historical monolithic in-memory fixture for existing migration/DAO tests.
    /// Production uses native storage; legacy adapters use init_at on staged files.
    pub fn memory() -> Result<Self, AppError> {
        let conn = Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        register_db_change_hook(&conn);

        let db = Self {
            conn: Mutex::new(conn),
            extension_conn: None,
            routing_generation: AtomicU64::new(0),
        };
        db.create_tables()?;
        db.ensure_model_pricing_seeded()?;

        Ok(db)
    }

    pub(crate) fn get_auto_vacuum_mode(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA auto_vacuum;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("读取 auto_vacuum 失败: {e}")))
    }

    /// Reclaim all free pages by consuming every incremental_vacuum result row.
    /// execute_batch steps only once and can therefore reclaim only one page.
    pub(crate) fn incremental_vacuum_on_conn(conn: &Connection) -> Result<(), AppError> {
        let mut stmt = conn
            .prepare("PRAGMA incremental_vacuum;")
            .map_err(|e| AppError::Database(format!("执行 incremental_vacuum 失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("执行 incremental_vacuum 失败: {e}")))?;
        while rows
            .next()
            .map_err(|e| AppError::Database(format!("执行 incremental_vacuum 失败: {e}")))?
            .is_some()
        {}
        Ok(())
    }

    fn has_user_tables(conn: &Connection) -> Result<bool, AppError> {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(format!("读取表数量失败: {e}")))?;
        Ok(count > 0)
    }

    pub(crate) fn ensure_incremental_auto_vacuum_on_conn(
        conn: &Connection,
    ) -> Result<bool, AppError> {
        let mode = Self::get_auto_vacuum_mode(conn)?;
        if mode == 2 {
            return Ok(false);
        }

        let has_tables = Self::has_user_tables(conn)?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(format!("设置 auto_vacuum 失败: {e}")))?;

        if !has_tables {
            return Ok(false);
        }

        conn.execute("VACUUM;", [])
            .map_err(|e| AppError::Database(format!("执行 VACUUM 失败: {e}")))?;
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(format!("恢复 foreign_keys 失败: {e}")))?;
        Ok(true)
    }

    pub(crate) fn ensure_incremental_auto_vacuum(&self) -> Result<bool, AppError> {
        let mode = {
            let conn = lock_conn!(self.conn);
            Self::get_auto_vacuum_mode(&conn)?
        };
        if mode == 2 {
            return Ok(false);
        }

        let has_tables = {
            let conn = lock_conn!(self.conn);
            Self::has_user_tables(&conn)?
        };
        if has_tables {
            log::info!(
                "Detected auto_vacuum={mode}, rebuilding database to enable incremental vacuum"
            );
            self.backup_database_file()?;
        }

        let rebuilt = {
            let conn = lock_conn!(self.conn);
            Self::ensure_incremental_auto_vacuum_on_conn(&conn)?
        };

        if rebuilt {
            log::info!("Incremental auto-vacuum enabled after database rebuild");
        } else {
            log::info!("Incremental auto-vacuum configured for new database");
        }

        Ok(rebuilt)
    }

    /// 检查 MCP 服务器表是否为空
    pub fn is_mcp_table_empty(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM mcp_servers", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count == 0)
    }

    /// 检查提示词表是否为空
    pub fn is_prompts_table_empty(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count == 0)
    }
}

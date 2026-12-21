#![allow(non_snake_case)]

use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::commands::sync_support::{
    post_sync_warning_from_result, run_post_import_sync, success_payload_with_warning,
};
use crate::database::backup::BackupEntry;
use crate::database::Database;
use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::services::skill::skill_state_write_guard;
use crate::services::sync_protocol::sync_mutex;
use crate::store::AppState;

async fn run_with_database_restore_lock<T, Start, Fut>(start_operation: Start) -> T
where
    Start: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let _sync_guard = sync_mutex().lock().await;
    start_operation().await
}

// Keep blocking restore work in one synchronous boundary for command tests.
fn run_database_restore<T>(
    db: &Database,
    restore: impl FnOnce(&Database) -> Result<T, AppError>,
) -> Result<T, AppError> {
    crate::proxy::security::runtime::update_security_runtime(db, |db| {
        let _skill_state_guard = skill_state_write_guard();
        restore(db)
    })
}

// ─── File import/export ──────────────────────────────────────

/// 导出数据库为 SQL 备份
#[tauri::command]
pub async fn export_config_to_file(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    let target_name = PathBuf::from(&filePath)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_owned();
    let parent_exists = PathBuf::from(&filePath)
        .parent()
        .is_some_and(std::path::Path::exists);
    log::info!("[ConfigExport] start file={target_name} parent_exists={parent_exists}");
    tauri::async_runtime::spawn_blocking(move || {
        let target_path = PathBuf::from(&filePath);
        db.export_sql(&target_path).inspect_err(|err| {
            log::warn!("[ConfigExport] export_sql failed file={target_name}: {err}");
        })?;
        let size = std::fs::metadata(&target_path).map(|m| m.len()).ok();
        log::info!("[ConfigExport] success file={target_name} bytes={size:?}");
        Ok::<_, AppError>(json!({
            "success": true,
            "message": "SQL exported successfully",
            "filePath": filePath
        }))
    })
    .await
    .map_err(|e| {
        log::warn!("[ConfigExport] spawn_blocking join failed: {e}");
        format!("导出配置失败: {e}")
    })?
    .map_err(|e: AppError| {
        log::warn!("[ConfigExport] command failed: {e}");
        e.to_string()
    })
}

/// 从 SQL 备份导入数据库
#[tauri::command]
pub async fn import_config_from_file(
    #[allow(non_snake_case)] filePath: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let app_state_for_sync = state.inner().clone();
    let db = app_state_for_sync.db.clone();
    let source_name = PathBuf::from(&filePath)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_owned();
    let source_size = std::fs::metadata(&filePath).map(|m| m.len()).ok();
    log::info!("[ConfigImport] start file={source_name} bytes={source_size:?}");
    run_with_database_restore_lock(move || {
        tauri::async_runtime::spawn_blocking(move || {
            let path_buf = PathBuf::from(&filePath);
            let backup_id =
                run_database_restore(&db, |db| db.import_sql(&path_buf)).inspect_err(|err| {
                    log::warn!("[ConfigImport] import_sql failed file={source_name}: {err}");
                })?;
            let warning =
                post_sync_warning_from_result(Ok(run_post_import_sync(&app_state_for_sync)));
            if let Some(msg) = warning.as_ref() {
                log::warn!("[ConfigImport] post-import sync warning: {msg}");
            }
            log::info!("[ConfigImport] success file={source_name} backup_id={backup_id}");
            Ok::<_, AppError>(success_payload_with_warning(backup_id, warning))
        })
    })
    .await
    .map_err(|e| {
        log::warn!("[ConfigImport] spawn_blocking join failed: {e}");
        format!("导入配置失败: {e}")
    })?
    .map_err(|e: AppError| {
        log::warn!("[ConfigImport] command failed: {e}");
        e.to_string()
    })
}

#[tauri::command]
pub async fn sync_current_providers_live(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let app_state = AppState::new(db);
        ProviderService::sync_current_to_live(&app_state)?;
        Ok::<_, AppError>(json!({
            "success": true,
            "message": "Live configuration synchronized"
        }))
    })
    .await
    .map_err(|e| format!("同步当前供应商失败: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

// ─── File dialogs ────────────────────────────────────────────

/// 保存文件对话框
#[tauri::command]
pub async fn save_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    #[allow(non_snake_case)] defaultName: String,
) -> Result<Option<String>, String> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("SQL", &["sql"])
        .set_file_name(&defaultName)
        .blocking_save_file();

    Ok(result.map(|p| p.to_string()))
}

/// 打开文件对话框
#[tauri::command]
pub async fn open_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("SQL", &["sql"])
        .blocking_pick_file();

    Ok(result.map(|p| p.to_string()))
}

/// 打开 ZIP 文件选择对话框
#[tauri::command]
pub async fn open_zip_file_dialog<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    let dialog = app.dialog();
    let result = dialog
        .file()
        .add_filter("ZIP / Skill", &["zip", "skill"])
        .blocking_pick_file();

    Ok(result.map(|p| p.to_string()))
}

// ─── Database backup management ─────────────────────────────

/// Manually create a database backup
#[tauri::command]
pub async fn create_db_backup(state: State<'_, AppState>) -> Result<String, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || match db.backup_database_file()? {
        Some(path) => Ok(path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default()),
        None => Err(AppError::Config(
            "Database file not found, backup skipped".to_string(),
        )),
    })
    .await
    .map_err(|e| format!("Backup failed: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// List all database backup files
#[tauri::command]
pub fn list_db_backups() -> Result<Vec<BackupEntry>, String> {
    Database::list_backups().map_err(|e| e.to_string())
}

/// Restore database from a backup file
#[tauri::command]
pub async fn restore_db_backup(
    state: State<'_, AppState>,
    filename: String,
) -> Result<String, String> {
    let app_state_for_sync = state.inner().clone();
    let db = app_state_for_sync.db.clone();
    run_with_database_restore_lock(move || {
        tauri::async_runtime::spawn_blocking(move || {
            let restored = run_database_restore(&db, |db| db.restore_from_backup(&filename))?;
            let warning =
                post_sync_warning_from_result(Ok(run_post_import_sync(&app_state_for_sync)));
            if let Some(message) = warning {
                // This legacy command returns only the restored filename, so keep
                // restore success and surface incomplete projection in the log.
                log::warn!("[Restore] post-import sync warning: {message}");
            }
            Ok::<_, AppError>(restored)
        })
    })
    .await
    .map_err(|e| format!("Restore failed: {e}"))?
    .map_err(|e: AppError| e.to_string())
}

/// Rename a database backup file
#[tauri::command]
pub fn rename_db_backup(
    #[allow(non_snake_case)] oldFilename: String,
    #[allow(non_snake_case)] newName: String,
) -> Result<String, String> {
    Database::rename_backup(&oldFilename, &newName).map_err(|e| e.to_string())
}

/// Delete a database backup file
#[tauri::command]
pub fn delete_db_backup(filename: String) -> Result<(), String> {
    Database::delete_backup(&filename).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::run_with_database_restore_lock;
    use crate::services::sync_protocol::sync_mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn manual_restore_starts_blocking_work_after_global_lock_acquisition() {
        let guard = sync_mutex().lock().await;
        let entered = Arc::new(AtomicBool::new(false));
        let entered_in_task = Arc::clone(&entered);
        let restore = run_with_database_restore_lock(move || {
            tokio::task::spawn_blocking(move || {
                entered_in_task.store(true, Ordering::SeqCst);
            })
        });
        tokio::pin!(restore);

        assert!(
            tokio::time::timeout(Duration::from_millis(40), restore.as_mut())
                .await
                .is_err(),
            "restore must wait while another sync operation holds the global lock"
        );
        assert!(!entered.load(Ordering::SeqCst));

        drop(guard);
        tokio::time::timeout(Duration::from_secs(1), restore.as_mut())
            .await
            .expect("restore should start after lock release")
            .expect("blocking restore task should complete");
        assert!(entered.load(Ordering::SeqCst));
    }
}

#[cfg(test)]
mod security_publication_tests {
    use super::run_database_restore;
    use crate::error::AppError;
    use crate::services::sync_protocol::security_publication_test_support::{
        assert_closed, assert_committed_unreadable_policy, assert_empty_policy, assert_published,
        legacy_source, source, Fixture, TestResult,
    };

    #[test]
    #[serial_test::serial]
    fn manual_sql_import_publishes_effective_policy() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        let path = fixture.home.path().join("import.sql");
        source(false)?.export_sql(&path)?;
        run_database_restore(&db, |db| db.import_sql(&path))?;
        assert_published(&db)
    }

    #[test]
    #[serial_test::serial]
    fn manual_backup_restore_publishes_effective_policy() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        fixture.backup(&source(false)?, "synthetic-policy.db")?;
        run_database_restore(&db, |db| db.restore_from_backup("synthetic-policy.db"))?;
        assert_published(&db)
    }

    #[test]
    #[serial_test::serial]
    fn manual_sql_import_committed_source_failure_is_closed() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        let path = fixture.home.path().join("unreadable.sql");
        source(true)?.export_sql(&path)?;
        let result = run_database_restore(&db, |db| db.import_sql(&path));
        assert_committed_unreadable_policy(&db)?;
        assert_eq!(
            result.err().map(|error| error.to_string()).as_deref(),
            Some("dlp_unavailable")
        );
        assert_closed()
    }

    #[test]
    #[serial_test::serial]
    fn manual_backup_restore_committed_source_failure_is_closed() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        fixture.backup(&source(true)?, "unreadable-policy.db")?;
        let result = run_database_restore(&db, |db| db.restore_from_backup("unreadable-policy.db"));
        assert_committed_unreadable_policy(&db)?;
        assert_eq!(
            result.err().map(|error| error.to_string()).as_deref(),
            Some("dlp_unavailable")
        );
        assert_closed()
    }

    #[test]
    #[serial_test::serial]
    fn manual_restore_closes_admission_before_save() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        run_database_restore(&db, |_| {
            assert_closed().map_err(|_| AppError::Message("admission remained open".into()))
        })?;
        Ok(())
    }

    #[test]
    #[serial_test::serial]
    fn manual_restore_save_error_after_commit_is_sanitized_and_closed() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        let path = fixture.home.path().join("committed.sql");
        source(false)?.export_sql(&path)?;
        let result = run_database_restore(&db, |db| {
            db.import_sql(&path)?;
            Err::<(), _>(AppError::Message("synthetic private save detail".into()))
        });
        assert_eq!(db.get_custom_security_rules()?[0].id, "imported-rule");
        assert_eq!(
            result.err().map(|error| error.to_string()).as_deref(),
            Some("dlp_unavailable")
        );
        assert_closed()
    }

    #[test]
    #[serial_test::serial]
    fn manual_restore_unwind_leaves_admission_closed() -> TestResult {
        const CHILD: &str = "VARYAI_SYNTHETIC_RESTORE_UNWIND_TEST";
        if std::env::var_os(CHILD).is_none() {
            // Deliberate unwinding poisons the process-global Skills write lock.
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "commands::import_export::security_publication_tests::manual_restore_unwind_leaves_admission_closed",
                ])
                .env(CHILD, "1")
                .output()?;
            assert!(
                output.status.success(),
                "isolated restore unwind regression failed"
            );
            return Ok(());
        }
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_database_restore(&db, |_| -> Result<(), AppError> {
                panic!("synthetic restore cancellation");
            })
        }));
        assert!(unwound.is_err());
        assert_closed()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn manual_restore_aborted_waiter_keeps_blocking_transaction_closed() -> TestResult {
        let fixture = Fixture::new()?;
        let db = fixture.target()?;
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (finish_tx, finish_rx) = std::sync::mpsc::channel();
        let task = tokio::task::spawn_blocking(move || {
            run_database_restore(&db, |_| {
                started_tx
                    .send(())
                    .map_err(|_| AppError::Message("fixture channel failed".into()))?;
                finish_rx
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .map_err(|_| AppError::Message("fixture channel failed".into()))?;
                Err::<(), _>(AppError::Message("synthetic interrupted restore".into()))
            })
        });
        started_rx.recv_timeout(std::time::Duration::from_secs(5))?;
        task.abort();
        let during = assert_closed();
        finish_tx.send(())?;
        let result = task.await?;
        during?;
        assert_eq!(
            result.err().map(|error| error.to_string()).as_deref(),
            Some("dlp_unavailable")
        );
        assert_closed()
    }

    #[test]
    #[serial_test::serial]
    fn manual_legacy_import_and_restore_clear_stale_policy() -> TestResult {
        let fixture = Fixture::new()?;
        let source = legacy_source()?;
        let path = fixture.home.path().join("legacy.sql");
        source.export_sql(&path)?;
        fixture.backup(&source, "legacy-policy.db")?;
        let db = fixture.target()?;
        run_database_restore(&db, |db| db.import_sql(&path))?;
        assert_empty_policy(&db)?;
        let db = fixture.target()?;
        run_database_restore(&db, |db| db.restore_from_backup("legacy-policy.db"))?;
        assert_empty_policy(&db)
    }
}

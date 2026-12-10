use crate::services::diagnostics::{
    self,
    operation::{Action, Operation},
    AgentDiagnosticSummary, DiagnosticBundleContext, ExportReport, LogConfigSummary, ProxySummary,
    FAILED,
};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri_plugin_dialog::DialogExt;

static EXPORTING: AtomicBool = AtomicBool::new(false);
struct ExportGuard;
impl Drop for ExportGuard {
    fn drop(&mut self) {
        EXPORTING.store(false, Ordering::Release);
    }
}

const CANONICAL_AGENTS: [&str; 22] = [
    "claude",
    "claude-desktop",
    "codex",
    "gemini",
    "grokbuild",
    "opencode",
    "openclaw",
    "hermes",
    "pi",
    "workbuddy",
    "workbuddy-ai",
    "qoder",
    "kimi",
    "qwen",
    "zcode",
    "deepseek-harness",
    "glm",
    "trae",
    "trae-intl",
    "t3code",
    "bosagent",
    "doubaowork",
];

fn default_bundle_filename() -> String {
    format!(
        "varyai-diagnostics-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    )
}

async fn build_bundle_context(state: &crate::AppState) -> DiagnosticBundleContext {
    let log_config = state
        .db
        .get_log_config()
        .map(|cfg| LogConfigSummary {
            enabled: cfg.enabled,
            level: cfg.level,
        })
        .unwrap_or_default();

    let proxy = state
        .proxy_service
        .get_status()
        .await
        .ok()
        .map(|status| ProxySummary {
            running: status.running,
            port: status.port,
            active_connections: status.active_connections,
            total_requests: status.total_requests,
            success_requests: status.success_requests,
            failed_requests: status.failed_requests,
            failover_count: status.failover_count,
            uptime_seconds: status.uptime_seconds,
            last_request_at: status.last_request_at,
        });

    let takeover = state.proxy_service.get_takeover_status().await.ok();
    let agents = CANONICAL_AGENTS
        .iter()
        .map(|agent| {
            let (takeover_active, waiting) = takeover
                .as_ref()
                .map(|status| match *agent {
                    "claude" => (status.claude, false),
                    "claude-desktop" => (status.claude_desktop, false),
                    "codex" => (status.codex, false),
                    "gemini" => (status.gemini, false),
                    "grokbuild" => (status.grokbuild, false),
                    "opencode" => (status.opencode, false),
                    "openclaw" => (status.openclaw, false),
                    "hermes" => (false, false),
                    "pi" => (status.pi, false),
                    "workbuddy" => (status.workbuddy, false),
                    "workbuddy-ai" => (status.workbuddy_ai, false),
                    "qoder" => (status.qoder, false),
                    "kimi" => (status.kimi, false),
                    "qwen" => (status.qwen, false),
                    "zcode" => (status.zcode, false),
                    "deepseek-harness" => (status.deepseek_harness, false),
                    "glm" => (status.glm, false),
                    "trae" => (status.trae, status.trae_waiting),
                    "trae-intl" => (status.trae_intl, false),
                    "bosagent" => (status.bosagent, false),
                    "t3code" => (status.t3code, false),
                    "doubaowork" => (status.doubaowork, status.doubaowork_waiting),
                    _ => (false, false),
                })
                .unwrap_or((false, false));

            AgentDiagnosticSummary {
                agent: (*agent).to_string(),
                takeover_active,
                connection_active: state.proxy_service.is_agent_connection_active(agent),
                waiting,
            }
        })
        .collect();

    DiagnosticBundleContext {
        log_config,
        proxy,
        agents,
        active_requests: crate::proxy::request_diagnostics::collect_active_requests_snapshot(),
        recent_agent_diagnostics:
            crate::proxy::request_diagnostics::snapshot_recent_agent_diagnostics(),
    }
}

#[tauri::command]
pub(crate) async fn export_application_log(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Option<ExportReport>, String> {
    EXPORTING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| FAILED)?;
    let guard = ExportGuard;
    let context = build_bundle_context(&state).await;

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let mut operation = Operation::start("application", Action::ExportLog);
        let Some(selected) = app
            .dialog()
            .file()
            .add_filter("ZIP Archive", &["zip"])
            .set_file_name(default_bundle_filename())
            .blocking_save_file()
        else {
            operation.cancelled();
            return Ok(None);
        };
        let result = (|| {
            let mut path = selected.into_path().map_err(|_| FAILED)?;
            if path
                .extension()
                .is_none_or(|ext| !ext.eq_ignore_ascii_case("zip"))
            {
                let corrected = path.with_extension("zip");
                // Never overwrite a different path than the native dialog approved.
                if corrected.exists() {
                    return Err(FAILED.into());
                }
                path = corrected;
            }
            crate::proxy::request_diagnostics::log_active_requests_snapshot();
            log::logger().flush();
            diagnostics::export_diagnostic_bundle(&path, context)
        })();
        operation.finish(&result);
        if let Ok(report) = &result {
            log::info!(
                "[Diagnostics] Diagnostic bundle saved source_bytes={} archive_bytes={} files={}",
                report.source_bytes,
                report.archive_bytes,
                report.file_count
            );
        }
        result.map(Some)
    })
    .await
    .map_err(|_| FAILED.to_owned())?
}

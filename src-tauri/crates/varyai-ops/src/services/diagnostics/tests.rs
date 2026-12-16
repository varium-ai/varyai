use super::*;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Cursor, Read},
    time::{Duration, SystemTime},
};
use zip::ZipArchive;

fn sample_context() -> DiagnosticBundleContext {
    let agents = [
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
        "doubaowork",
    ]
    .into_iter()
    .map(|agent| AgentDiagnosticSummary {
        agent: agent.to_string(),
        takeover_active: matches!(agent, "claude" | "codex"),
        connection_active: agent == "trae-intl",
        waiting: agent == "doubaowork",
    })
    .collect();

    DiagnosticBundleContext {
        log_config: LogConfigSummary {
            enabled: true,
            level: "info".to_string(),
        },
        proxy: Some(ProxySummary {
            running: true,
            port: 15722,
            active_connections: 2,
            total_requests: 12,
            success_requests: 10,
            failed_requests: 2,
            failover_count: 1,
            uptime_seconds: 95,
            last_request_at: Some("2026-11-30T02:00:00Z".to_string()),
        }),
        agents,
        active_requests: vec![varyai_backend::proxy::request_diagnostics::ActiveRequestSnapshot {
            req_id: "req-abc123".to_string(),
            agent: "codex",
            route: "/intent/v1/responses".to_string(),
            stage: "upstream_send",
            streaming: true,
            provider_id: Some("prov-1".to_string()),
            model: Some("synthetic-model".to_string()),
            protocol: Some("OpenAIResponses"),
            attempts: 1,
            chunks: 0,
            elapsed_ms: 4200,
            stage_elapsed_ms: 4100,
        }],
        recent_agent_diagnostics: vec![
            "[2026-11-30 10:00:00.123] [AgentDiag] HTTP_ERROR req_id=req-001 agent=claude status=400"
                .to_string(),
        ],
    }
}

#[test]
fn bundle_exports_allowlisted_logs_crash_files_and_sanitized_summary() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    let crash_dir = dir.path().join("root");
    fs::create_dir_all(&log_dir).unwrap();
    fs::create_dir_all(&crash_dir).unwrap();

    let raw_active = [
        b"INFO operation=connect status=started\n".as_slice(),
        b"INFO\0raw\xffbytes-last line without newline",
    ]
    .concat();
    fs::write(log_dir.join("varyai.log"), &raw_active).unwrap();

    let older = log_dir.join("varyai_2026-11-28_10-00-00.log");
    let middle = log_dir.join("varyai_2026-11-29_10-00-00.log");
    let newest = log_dir.join("varyai.log.1");
    fs::write(&older, "older rotation").unwrap();
    std::thread::sleep(Duration::from_millis(15));
    fs::write(&middle, "middle rotation").unwrap();
    std::thread::sleep(Duration::from_millis(15));
    fs::write(&newest, "newest rotation").unwrap();

    // Non-allowlisted neighboring files must never enter the zip.
    fs::write(log_dir.join("config.json"), "synthetic secret config").unwrap();
    fs::write(log_dir.join("other.log"), "unrelated log").unwrap();
    fs::create_dir_all(log_dir.join("nested")).unwrap();
    fs::write(crash_dir.join("varyai.db"), "sqlite bytes").unwrap();
    fs::write(crash_dir.join("crash.log"), "panic stack line 1\n").unwrap();
    fs::write(crash_dir.join("crash.log.1"), "older panic stack\n").unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(
        log_dir.join("config.json"),
        log_dir.join("varyai_2026-11-30_symlink.log"),
    )
    .unwrap();

    let destination = dir.path().join("bundle.zip");
    let report =
        export_diagnostic_bundle_from_dirs(&log_dir, &crash_dir, &destination, sample_context())
            .unwrap();
    assert!(report.archive_bytes > 0);
    assert_eq!(report.file_count, 6);

    let mut archive = ZipArchive::new(File::open(&destination).unwrap()).unwrap();
    let names: BTreeSet<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().to_string())
        .collect();
    assert!(names.contains("logs/varyai.log"));
    assert!(names.contains("logs/varyai.log.1"));
    assert!(names.contains("logs/varyai_2026-11-29_10-00-00.log"));
    assert!(!names.contains("logs/varyai_2026-11-28_10-00-00.log"));
    assert!(names.contains("crash/crash.log"));
    assert!(names.contains("crash/crash.log.1"));
    assert!(names.contains("diagnostics-summary.json"));
    assert!(!names.iter().any(|n| n.contains("config.json")));
    assert!(!names.iter().any(|n| n.contains("varyai.db")));
    assert!(!names.iter().any(|n| n.contains("other.log")));
    assert!(!names.iter().any(|n| n.contains("symlink")));

    let mut actual_active = Vec::new();
    archive
        .by_name("logs/varyai.log")
        .unwrap()
        .read_to_end(&mut actual_active)
        .unwrap();
    assert_eq!(actual_active, raw_active);

    let summary_text = {
        let mut s = String::new();
        archive
            .by_name("diagnostics-summary.json")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    };
    let summary_json: serde_json::Value = serde_json::from_str(&summary_text).unwrap();
    assert_eq!(summary_json["schemaVersion"], 1);
    assert_eq!(summary_json["agents"].as_array().unwrap().len(), 21);
    assert_eq!(summary_json["proxy"]["port"], 15722);
    assert_eq!(summary_json["activeRequests"][0]["agent"], "codex");
    assert!(!summary_text.contains(&dir.path().display().to_string()));
    assert!(!summary_text.contains("synthetic secret config"));
}

#[test]
fn bundle_exports_when_only_crash_log_or_rotated_log_exists() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    let crash_dir = dir.path().join("root");
    fs::create_dir_all(&log_dir).unwrap();
    fs::create_dir_all(&crash_dir).unwrap();
    fs::write(log_dir.join("varyai.log"), "").unwrap();
    fs::write(crash_dir.join("crash.log"), "panic happened\n").unwrap();

    let destination = dir.path().join("crash-only.zip");
    let report = export_diagnostic_bundle_from_dirs(
        &log_dir,
        &crash_dir,
        &destination,
        DiagnosticBundleContext::default(),
    )
    .unwrap();
    assert_eq!(report.file_count, 2);

    let archive = ZipArchive::new(File::open(&destination).unwrap()).unwrap();
    let names: BTreeSet<String> = (0..archive.len())
        .map(|i| archive.file_names().nth(i).unwrap().to_string())
        .collect();
    assert!(!names.contains("logs/varyai.log"));
    assert!(names.contains("crash/crash.log"));
    assert!(names.contains("diagnostics-summary.json"));
}

#[test]
fn bundle_rejects_missing_and_empty_logs_when_no_sources_exist() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    let crash_dir = dir.path().join("root");
    fs::create_dir_all(&log_dir).unwrap();
    fs::create_dir_all(&crash_dir).unwrap();

    let destination = dir.path().join("bundle.zip");
    fs::write(&destination, "existing destination").unwrap();
    assert_eq!(
        export_diagnostic_bundle_from_dirs(
            &log_dir,
            &crash_dir,
            &destination,
            DiagnosticBundleContext::default(),
        )
        .unwrap_err(),
        MISSING
    );

    fs::write(log_dir.join("varyai.log"), "").unwrap();
    assert_eq!(
        export_diagnostic_bundle_from_dirs(
            &log_dir,
            &crash_dir,
            &destination,
            DiagnosticBundleContext::default(),
        )
        .unwrap_err(),
        EMPTY
    );
    assert_eq!(
        fs::read_to_string(&destination).unwrap(),
        "existing destination"
    );
}

#[test]
fn bundle_never_replaces_live_sources_or_hardlinks() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    let crash_dir = dir.path().join("root");
    fs::create_dir_all(&log_dir).unwrap();
    fs::create_dir_all(&crash_dir).unwrap();

    let source = log_dir.join("varyai.log");
    fs::write(&source, "INFO source remains intact\n").unwrap();
    assert_eq!(
        export_diagnostic_bundle_from_dirs(
            &log_dir,
            &crash_dir,
            &source,
            DiagnosticBundleContext::default(),
        )
        .unwrap_err(),
        SAME_SOURCE
    );

    let alias = dir.path().join("alias.zip");
    fs::hard_link(&source, &alias).unwrap();
    assert_eq!(
        export_diagnostic_bundle_from_dirs(
            &log_dir,
            &crash_dir,
            &alias,
            DiagnosticBundleContext::default(),
        )
        .unwrap_err(),
        SAME_SOURCE
    );
    assert_eq!(
        fs::read_to_string(source).unwrap(),
        "INFO source remains intact\n"
    );
}

#[cfg(unix)]
#[test]
fn bundle_rejects_symlink_destinations() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    let crash_dir = dir.path().join("root");
    fs::create_dir_all(&log_dir).unwrap();
    fs::create_dir_all(&crash_dir).unwrap();

    let source = log_dir.join("varyai.log");
    let alias = dir.path().join("alias.zip");
    fs::write(&source, "INFO source\n").unwrap();
    std::os::unix::fs::symlink(&source, &alias).unwrap();
    assert!(export_diagnostic_bundle_from_dirs(
        &log_dir,
        &crash_dir,
        &alias,
        DiagnosticBundleContext::default(),
    )
    .is_err());
    assert!(fs::symlink_metadata(alias)
        .unwrap()
        .file_type()
        .is_symlink());
}

#[test]
fn bundle_snapshot_ignores_new_appends_and_bounds_large_files_from_tail() {
    let mut output = Vec::new();
    let written = write_snapshot(Cursor::new(b"INFO old\nINFO new\n"), 9, &mut output).unwrap();
    assert_eq!(output, b"INFO old\n");
    assert_eq!(written, 9);
    assert!(write_snapshot(Cursor::new(b"short"), 9, &mut Vec::new()).is_err());

    let mut tail_output = Vec::new();
    let res = copy_bounded_snapshot(
        &mut Cursor::new(b"0123456789ABCDEF"),
        Some(6),
        &mut tail_output,
    )
    .unwrap();
    assert!(res.truncated);
    assert_eq!(res.written_bytes, 6);
    assert_eq!(tail_output, b"ABCDEF");
}

#[test]
fn rotated_log_filename_matcher_is_strict() {
    assert!(is_rotated_varyai_log("varyai_2026-11-30_10-00-00.log"));
    assert!(is_rotated_varyai_log("varyai_2026-11-30_10-00-00.log.bak"));
    assert!(is_rotated_varyai_log("varyai.log.1"));
    assert!(!is_rotated_varyai_log("varyai.log"));
    assert!(!is_rotated_varyai_log("varyai_.log"));
    assert!(!is_rotated_varyai_log("varyai.log.bak"));
    assert!(!is_rotated_varyai_log("config.json"));
    assert!(!is_rotated_varyai_log("../varyai.log.1"));
    assert_ne!(
        SystemTime::UNIX_EPOCH,
        SystemTime::UNIX_EPOCH + Duration::from_secs(1)
    );
}

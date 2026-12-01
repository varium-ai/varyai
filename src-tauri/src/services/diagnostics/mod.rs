//! Export a strict-allowlist diagnostic ZIP bundle with raw logs and sanitized runtime summary.
pub(crate) mod operation;
#[cfg(test)]
mod tests;

use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use zip::write::SimpleFileOptions;

pub(crate) const FAILED: &str = "diagnostics.exportFailed";
pub(crate) const MISSING: &str = "diagnostics.logMissing";
pub(crate) const EMPTY: &str = "diagnostics.logEmpty";
pub(crate) const SAME_SOURCE: &str = "diagnostics.sameSource";

pub(crate) const MAX_ROTATED_LOGS: usize = 2;
pub(crate) const MAX_ROTATED_LOG_BYTES: u64 = 25 * 1024 * 1024;
pub(crate) const MAX_CRASH_LOG_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportReport {
    pub source_bytes: u64,
    pub archive_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LogConfigSummary {
    pub enabled: bool,
    pub level: String,
}

impl Default for LogConfigSummary {
    fn default() -> Self {
        Self {
            enabled: true,
            level: "info".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProxySummary {
    pub running: bool,
    pub port: u16,
    pub active_connections: usize,
    pub total_requests: u64,
    pub success_requests: u64,
    pub failed_requests: u64,
    pub failover_count: u64,
    pub uptime_seconds: u64,
    pub last_request_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentDiagnosticSummary {
    pub agent: String,
    pub takeover_active: bool,
    pub connection_active: bool,
    pub waiting: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DiagnosticBundleContext {
    pub log_config: LogConfigSummary,
    pub proxy: Option<ProxySummary>,
    pub agents: Vec<AgentDiagnosticSummary>,
    pub active_requests: Vec<crate::proxy::request_diagnostics::ActiveRequestSnapshot>,
    pub recent_agent_diagnostics: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlatformSummary {
    os: &'static str,
    arch: &'static str,
    family: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BundleIncludedFile {
    archive_path: String,
    size_bytes: u64,
    kind: &'static str,
    truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticSummary {
    schema_version: u32,
    exported_at: String,
    app_version: &'static str,
    platform: PlatformSummary,
    log_config: LogConfigSummary,
    proxy: Option<ProxySummary>,
    agents: Vec<AgentDiagnosticSummary>,
    active_requests: Vec<crate::proxy::request_diagnostics::ActiveRequestSnapshot>,
    recent_agent_diagnostics: Vec<String>,
    included_files: Vec<BundleIncludedFile>,
    missing_optional_files: Vec<&'static str>,
}

struct CollectedSource {
    path: PathBuf,
    archive_path: String,
    kind: &'static str,
    max_bytes: Option<u64>,
}

struct CollectedBundle {
    sources: Vec<CollectedSource>,
    active_log_path: PathBuf,
    missing_optional_files: Vec<&'static str>,
}

pub(crate) fn export_diagnostic_bundle(
    destination: &Path,
    context: DiagnosticBundleContext,
) -> Result<ExportReport, String> {
    export_diagnostic_bundle_from_dirs(
        &crate::panic_hook::get_log_dir(),
        &crate::panic_hook::get_crash_log_dir(),
        destination,
        context,
    )
}

pub(crate) fn export_diagnostic_bundle_from_dirs(
    log_dir: &Path,
    crash_dir: &Path,
    destination: &Path,
    context: DiagnosticBundleContext,
) -> Result<ExportReport, String> {
    let collected = collect_bundle_sources(log_dir, crash_dir)?;
    let source_paths = source_paths_for_validation(&collected);
    validate_destination(&source_paths, destination)?;

    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(FAILED)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|_| FAILED)?;
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut included_files = Vec::with_capacity(collected.sources.len() + 1);
    let mut source_bytes: u64 = 0;

    {
        let mut writer = zip::ZipWriter::new(temporary.as_file_mut());
        for source in &collected.sources {
            writer
                .start_file(&source.archive_path, options)
                .map_err(|_| FAILED)?;
            let mut file = File::open(&source.path).map_err(|_| FAILED)?;
            let snapshot = copy_bounded_snapshot(&mut file, source.max_bytes, &mut writer)?;
            source_bytes = source_bytes
                .checked_add(snapshot.written_bytes)
                .ok_or(FAILED)?;
            included_files.push(BundleIncludedFile {
                archive_path: source.archive_path.clone(),
                size_bytes: snapshot.written_bytes,
                kind: source.kind,
                truncated: snapshot.truncated,
            });
        }

        let summary = DiagnosticSummary {
            schema_version: 1,
            exported_at: chrono::Utc::now().to_rfc3339(),
            app_version: env!("CARGO_PKG_VERSION"),
            platform: PlatformSummary {
                os: std::env::consts::OS,
                arch: std::env::consts::ARCH,
                family: std::env::consts::FAMILY,
            },
            log_config: context.log_config,
            proxy: context.proxy,
            agents: context.agents,
            active_requests: context.active_requests,
            recent_agent_diagnostics: context.recent_agent_diagnostics,
            included_files,
            missing_optional_files: collected.missing_optional_files,
        };
        let summary_bytes = serde_json::to_vec_pretty(&summary).map_err(|_| FAILED)?;
        source_bytes = source_bytes
            .checked_add(summary_bytes.len() as u64)
            .ok_or(FAILED)?;
        writer
            .start_file("diagnostics-summary.json", options)
            .map_err(|_| FAILED)?;
        writer.write_all(&summary_bytes).map_err(|_| FAILED)?;
        writer.finish().map_err(|_| FAILED)?;
    }

    temporary.as_file_mut().sync_all().map_err(|_| FAILED)?;
    let archive_bytes = temporary.as_file().metadata().map_err(|_| FAILED)?.len();
    validate_destination(&source_paths, destination)?;
    temporary.persist(destination).map_err(|_| FAILED)?;

    Ok(ExportReport {
        source_bytes,
        archive_bytes,
        file_count: collected.sources.len() + 1,
    })
}

fn collect_bundle_sources(log_dir: &Path, crash_dir: &Path) -> Result<CollectedBundle, String> {
    let mut sources = Vec::new();
    let mut missing_optional_files = Vec::new();
    let active_log_path = log_dir.join("varyai.log");
    let mut active_log_empty = false;

    match fs::symlink_metadata(&active_log_path) {
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err(FAILED.into());
            }
            if meta.len() == 0 {
                active_log_empty = true;
            } else {
                sources.push(CollectedSource {
                    path: active_log_path.clone(),
                    archive_path: "logs/varyai.log".to_string(),
                    kind: "active_log",
                    max_bytes: None,
                });
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            missing_optional_files.push("varyai.log");
        }
        Err(_) => return Err(FAILED.into()),
    }

    for (name, path) in collect_rotated_logs(log_dir) {
        sources.push(CollectedSource {
            path,
            archive_path: format!("logs/{name}"),
            kind: "rotated_log",
            max_bytes: Some(MAX_ROTATED_LOG_BYTES),
        });
    }

    let crash_log_path = crash_dir.join("crash.log");
    match collect_optional_crash_file(&crash_log_path)? {
        Some(path) => sources.push(CollectedSource {
            path,
            archive_path: "crash/crash.log".to_string(),
            kind: "crash_log",
            max_bytes: Some(MAX_CRASH_LOG_BYTES),
        }),
        None => missing_optional_files.push("crash.log"),
    }

    let rotated_crash_path = crate::panic_hook::rotated_crash_log_path(&crash_log_path, 1);
    if let Some(path) = collect_optional_crash_file(&rotated_crash_path)? {
        sources.push(CollectedSource {
            path,
            archive_path: "crash/crash.log.1".to_string(),
            kind: "crash_log",
            max_bytes: Some(MAX_CRASH_LOG_BYTES),
        });
    }

    if sources.is_empty() {
        return Err(if active_log_empty { EMPTY } else { MISSING }.into());
    }

    Ok(CollectedBundle {
        sources,
        active_log_path,
        missing_optional_files,
    })
}

fn collect_rotated_logs(log_dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(log_dir) else {
        return Vec::new();
    };
    let mut rotated = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let name = name_os.to_string_lossy().into_owned();
        if !is_rotated_varyai_log(&name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
            continue;
        }
        let modified_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        rotated.push((modified_nanos, name, path));
    }
    rotated.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    rotated.truncate(MAX_ROTATED_LOGS);
    rotated
        .into_iter()
        .map(|(_, name, path)| (name, path))
        .collect()
}

fn is_rotated_varyai_log(file_name: &str) -> bool {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return false;
    }
    if let Some(rest) = file_name.strip_prefix("varyai_") {
        return rest
            .strip_suffix(".log")
            .or_else(|| rest.strip_suffix(".log.bak"))
            .is_some_and(|mid| !mid.is_empty());
    }
    if let Some(rest) = file_name.strip_prefix("varyai.log.") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn collect_optional_crash_file(path: &Path) -> Result<Option<PathBuf>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
                return Ok(None);
            }
            Ok(Some(path.to_path_buf()))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Ok(None),
    }
}

fn source_paths_for_validation(collected: &CollectedBundle) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = collected.sources.iter().map(|s| s.path.clone()).collect();
    if !paths.iter().any(|p| p == &collected.active_log_path)
        && fs::symlink_metadata(&collected.active_log_path).is_ok()
    {
        paths.push(collected.active_log_path.clone());
    }
    paths
}

fn validate_destination(sources: &[PathBuf], destination: &Path) -> Result<(), String> {
    match fs::symlink_metadata(destination) {
        Ok(metadata) => {
            for source in sources {
                if fs::symlink_metadata(source).is_ok()
                    && same_file::is_same_file(source, destination).map_err(|_| FAILED)?
                {
                    return Err(SAME_SOURCE.into());
                }
            }
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err(FAILED.into());
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(FAILED.into()),
    }
    Ok(())
}

struct SnapshotCopyResult {
    written_bytes: u64,
    truncated: bool,
}

fn copy_bounded_snapshot<R: Read + Seek, W: Write>(
    input: &mut R,
    max_bytes: Option<u64>,
    output: &mut W,
) -> Result<SnapshotCopyResult, String> {
    let total_size = input.seek(SeekFrom::End(0)).map_err(|_| FAILED)?;
    let (start_offset, expected, truncated) = match max_bytes {
        Some(cap) if total_size > cap => (total_size - cap, cap, true),
        _ => (0, total_size, false),
    };
    input
        .seek(SeekFrom::Start(start_offset))
        .map_err(|_| FAILED)?;
    let written_bytes = write_snapshot(input, expected, output)?;
    Ok(SnapshotCopyResult {
        written_bytes,
        truncated,
    })
}

fn write_snapshot(input: impl Read, size: u64, output: &mut impl Write) -> Result<u64, String> {
    let copied = io::copy(&mut input.take(size), output).map_err(|_| FAILED)?;
    if copied != size {
        return Err(FAILED.into());
    }
    Ok(copied)
}

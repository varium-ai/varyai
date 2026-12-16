#[cfg(any(target_os = "macos", target_os = "windows", test))]
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "macos", target_os = "windows", test))]
use sha2::{Digest, Sha256};
use std::collections::HashMap;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
use std::io::{Seek, SeekFrom, Write};
#[cfg(any(target_os = "macos", target_os = "windows", test))]
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::sync::watch;

#[cfg(not(test))]
use std::sync::{Mutex, OnceLock};

const API_BASE_URL: &str = match option_env!("VARYAI_AGENT_PACKAGES_BASE_URL") {
    Some(value) => value,
    None => "https://www.varyai.net",
};
const MANIFEST_PATH: &str = "/api/v1/agent-packages/latest";
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_PACKAGE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const MAX_RESUME_ATTEMPTS: usize = 5;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/157.0.0.0 Safari/537.36";

#[cfg(not(test))]
const MANIFEST_CACHE_TTL: Duration = Duration::from_secs(120);

#[cfg(not(test))]
struct CachedManifest {
    captured_at: Instant,
    manifest: Option<AgentPackagesManifest>,
}

#[cfg(not(test))]
static MANIFEST_CACHE: OnceLock<Mutex<Option<CachedManifest>>> = OnceLock::new();

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct AgentPackageEntry {
    pub app: String,
    pub platform: String,
    pub architecture: String,
    pub format: String,
    pub version: String,
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub url: String,
    pub signature_verified: bool,
    #[serde(default)]
    pub bundle_id: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub msix_name: Option<String>,
    #[serde(default)]
    pub publisher_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct AgentPackagesManifest {
    pub schema_version: u32,
    pub generated_at: String,
    pub publisher_signature_verified: bool,
    pub packages: Vec<AgentPackageEntry>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DesktopAgentInstallerInfo {
    pub app: String,
    pub version: String,
    pub size_bytes: u64,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DesktopInstallProgress {
    pub stage: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedPlatformPackages {
    pub main: AgentPackageEntry,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
static CONTENT_RANGE_RE: Lazy<regex::Regex> = Lazy::new(|| {
    regex::Regex::new(r"^bytes (\d+)-(\d+)/(\d+)$").expect("valid Content-Range regex")
});

fn manifest_endpoint(base: &str) -> Option<reqwest::Url> {
    let url =
        reqwest::Url::parse(&format!("{}{}", base.trim_end_matches('/'), MANIFEST_PATH)).ok()?;
    let is_https = url.scheme() == "https";
    let is_loopback_http =
        url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    (is_https || is_loopback_http).then_some(url)
}

pub(super) fn current_platform() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("macos")
    } else if cfg!(target_os = "windows") {
        Some("windows")
    } else {
        None
    }
}

pub(super) fn current_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
}

fn valid_filename(name: &str, format: &str) -> bool {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return false;
    }
    name.to_ascii_lowercase().ends_with(&format!(".{format}"))
}

fn valid_package_url(raw: &str, filename: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    let is_https = url.scheme() == "https";
    let is_loopback_http = cfg!(test)
        && url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    if !(is_https || is_loopback_http)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || raw.contains('#')
    {
        return None;
    }
    if !cfg!(test) && url.port().is_some() {
        return None;
    }
    let path = url.path();
    let lower = path.to_ascii_lowercase();
    if !path.starts_with('/')
        || !path.ends_with(&format!("/{filename}"))
        || lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
        || path.split('/').any(|seg| seg == "." || seg == "..")
    {
        return None;
    }
    Some(url)
}

fn valid_identity(entry: &AgentPackageEntry) -> bool {
    match (
        entry.app.as_str(),
        entry.platform.as_str(),
        entry.format.as_str(),
    ) {
        ("codex", "macos", "dmg") => {
            entry.signature_verified
                && matches!(entry.architecture.as_str(), "universal" | "arm64" | "x64")
                && entry.bundle_id.as_deref() == Some("com.openai.codex")
                && entry.team_id.as_deref() == Some("2DC432GLL2")
                && entry.msix_name.is_none()
                && entry.publisher_id.is_none()
        }
        ("claude-desktop", "macos", "dmg") => {
            entry.signature_verified
                && matches!(entry.architecture.as_str(), "universal" | "arm64" | "x64")
                && entry.bundle_id.as_deref() == Some("com.anthropic.claudefordesktop")
                && entry.team_id.as_deref() == Some("Q6L2SF6YDW")
                && entry.msix_name.is_none()
                && entry.publisher_id.is_none()
        }
        ("codex", "windows", "msix") => {
            entry.signature_verified
                && matches!(entry.architecture.as_str(), "x64" | "arm64")
                && entry.msix_name.as_deref() == Some("OpenAI.Codex")
                && entry.publisher_id.as_deref() == Some("2p2nqsd0c76g0")
                && entry.bundle_id.is_none()
                && entry.team_id.is_none()
        }
        ("claude-desktop", "windows", "msix") => {
            entry.signature_verified
                && matches!(entry.architecture.as_str(), "x64" | "arm64")
                && matches!(
                    entry.msix_name.as_deref(),
                    Some("Claude" | "AnthropicPBC.Claude")
                )
                && entry.publisher_id.as_deref() == Some("pzs8sxrjxfjjc")
                && entry.bundle_id.is_none()
                && entry.team_id.is_none()
        }
        ("codex", "windows", "xml") => {
            !entry.signature_verified
                && entry.architecture == "license"
                && entry.bundle_id.is_none()
                && entry.team_id.is_none()
                && entry.msix_name.is_none()
                && entry.publisher_id.is_none()
        }
        ("codex" | "claude-desktop", "macos", "zip") => {
            entry.signature_verified
                && matches!(entry.architecture.as_str(), "universal" | "arm64" | "x64")
        }
        ("codex" | "claude-desktop", "windows", "exe") => {
            entry.signature_verified && matches!(entry.architecture.as_str(), "x64" | "arm64")
        }
        _ => false,
    }
}

pub(super) fn parse_and_validate_manifest(bytes: &[u8]) -> Option<AgentPackagesManifest> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    let manifest: AgentPackagesManifest = serde_json::from_slice(bytes).ok()?;
    if manifest.schema_version != 1
        || manifest.generated_at.trim().is_empty()
        || !manifest.publisher_signature_verified
        || manifest.packages.is_empty()
        || manifest.packages.len() > 32
    {
        return None;
    }
    let mut signed_count = 0usize;
    for entry in &manifest.packages {
        if entry.version.is_empty()
            || entry.version.len() > 64
            || !entry
                .version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return None;
        }
        if entry.size_bytes == 0 || entry.size_bytes > MAX_PACKAGE_BYTES {
            return None;
        }
        if entry.sha256.len() != 64
            || !entry
                .sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        if !valid_filename(&entry.filename, &entry.format)
            || valid_package_url(&entry.url, &entry.filename).is_none()
            || !valid_identity(entry)
        {
            return None;
        }
        if entry.format != "xml" {
            signed_count += 1;
        }
    }
    (signed_count > 0).then_some(manifest)
}

pub(super) fn select_for_platform(
    manifest: &AgentPackagesManifest,
    app: &str,
    platform: &str,
    arch: &str,
) -> Option<ResolvedPlatformPackages> {
    let main = match platform {
        "macos" => manifest
            .packages
            .iter()
            .find(|pkg| {
                pkg.app == app
                    && pkg.platform == "macos"
                    && pkg.architecture == "universal"
                    && pkg.format == "dmg"
            })
            .or_else(|| {
                manifest.packages.iter().find(|pkg| {
                    pkg.app == app
                        && pkg.platform == "macos"
                        && pkg.architecture == arch
                        && matches!(pkg.format.as_str(), "dmg" | "zip")
                })
            })?
            .clone(),
        "windows" => manifest
            .packages
            .iter()
            .find(|pkg| {
                pkg.app == app
                    && pkg.platform == "windows"
                    && pkg.architecture == arch
                    && pkg.format == "msix"
            })?
            .clone(),
        _ => return None,
    };
    Some(ResolvedPlatformPackages { main })
}

async fn fetch_manifest_from(
    client: &reqwest::Client,
    base_url: &str,
) -> Option<AgentPackagesManifest> {
    let endpoint = manifest_endpoint(base_url)?;
    let mut response = client
        .get(endpoint)
        .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_MANIFEST_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    parse_and_validate_manifest(&bytes)
}

pub(super) async fn fetch_manifest(client: &reqwest::Client) -> Option<AgentPackagesManifest> {
    #[cfg(not(test))]
    if let Ok(guard) = MANIFEST_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        if let Some(cached) = guard.as_ref() {
            if cached.captured_at.elapsed() < MANIFEST_CACHE_TTL {
                return cached.manifest.clone();
            }
        }
    }
    let fetched = fetch_manifest_from(client, API_BASE_URL).await;
    #[cfg(not(test))]
    if let Ok(mut guard) = MANIFEST_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(CachedManifest {
            captured_at: Instant::now(),
            manifest: fetched.clone(),
        });
    }
    fetched
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) async fn resolve_current(
    client: &reqwest::Client,
    app: &str,
) -> Option<ResolvedPlatformPackages> {
    let platform = current_platform()?;
    let manifest = fetch_manifest(client).await?;
    select_for_platform(&manifest, app, platform, current_arch())
}

pub(super) async fn installers_for_current_platform(
    client: &reqwest::Client,
) -> HashMap<String, DesktopAgentInstallerInfo> {
    let mut out = HashMap::new();
    let Some(platform) = current_platform() else {
        return out;
    };
    let Some(manifest) = fetch_manifest(client).await else {
        return out;
    };
    let arch = current_arch();
    for app in ["claude-desktop", "codex"] {
        if let Some(resolved) = select_for_platform(&manifest, app, platform, arch) {
            out.insert(
                app.to_owned(),
                DesktopAgentInstallerInfo {
                    app: app.to_owned(),
                    version: resolved.main.version,
                    size_bytes: resolved.main.size_bytes,
                    format: resolved.main.format,
                },
            );
        }
    }
    out
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn host_matches(url: &reqwest::Url, allowed_hosts: &[&str]) -> bool {
    url.host_str().is_some_and(|host| {
        allowed_hosts
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed))
    })
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn parse_content_range_start_total(header: &str) -> Option<(u64, u64)> {
    let caps = CONTENT_RANGE_RE.captures(header.trim())?;
    let start = caps.get(1)?.as_str().parse::<u64>().ok()?;
    let total = caps.get(3)?.as_str().parse::<u64>().ok()?;
    Some((start, total))
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DownloadState {
    Downloading,
    Interrupted,
    Cancelled,
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    Finished,
}

#[derive(Clone)]
pub(super) struct CancelToken(watch::Sender<DownloadState>);

impl CancelToken {
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(super) fn new() -> Self {
        Self(watch::channel(DownloadState::Downloading).0)
    }

    // Both Stop and the handoff to verification compete for the same transition.
    fn finish_as(&self, next: DownloadState) -> bool {
        self.0.send_if_modified(|state| {
            if *state != DownloadState::Downloading
                && !(next == DownloadState::Cancelled && *state == DownloadState::Interrupted)
            {
                return false;
            }
            *state = next;
            true
        })
    }

    pub(super) fn cancel(&self) -> bool {
        self.finish_as(DownloadState::Cancelled)
    }

    pub(super) fn resume(&self) -> bool {
        self.0.send_if_modified(|state| {
            if *state != DownloadState::Interrupted {
                return false;
            }
            *state = DownloadState::Downloading;
            true
        })
    }

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    async fn wait_for_resume(&self, notify: impl FnOnce()) -> Result<(), String> {
        let mut receiver = self.0.subscribe();
        if !self.finish_as(DownloadState::Interrupted) {
            return Err("cancelled".into());
        }
        notify();
        let state = receiver
            .wait_for(|state| *state != DownloadState::Interrupted)
            .await
            .map_err(|_| "cancelled".to_owned())?;
        if *state == DownloadState::Downloading {
            Ok(())
        } else {
            Err("cancelled".into())
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(super) fn finish_download(&self) -> Result<(), String> {
        if self.finish_as(DownloadState::Finished) || !self.is_cancelled() {
            Ok(())
        } else {
            Err("cancelled".to_owned())
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(super) fn is_cancelled(&self) -> bool {
        *self.0.borrow() == DownloadState::Cancelled
    }

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(super) fn ptr_eq(&self, other: &Self) -> bool {
        self.0.same_channel(&other.0)
    }

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(super) async fn cancelled(&self) {
        let _ = self
            .0
            .subscribe()
            .wait_for(|state| *state == DownloadState::Cancelled)
            .await;
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
async fn sleep_or_cancel(delay: Duration, cancel: Option<&CancelToken>) -> Result<(), String> {
    if let Some(token) = cancel {
        tokio::select! {
            biased;
            _ = token.cancelled() => Err("cancelled".to_owned()),
            _ = tokio::time::sleep(delay) => Ok(()),
        }
    } else {
        tokio::time::sleep(delay).await;
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(super) struct ExpectedPackage<'a> {
    pub(super) size: Option<u64>,
    pub(super) sha256: Option<&'a str>,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
async fn retry_download(
    attempt: &mut usize,
    timed_out: bool,
    downloaded: u64,
    total: Option<u64>,
    cancel: Option<&CancelToken>,
    progress: &mut impl FnMut(DesktopInstallProgress),
) -> Result<(), String> {
    if let Some(token) =
        cancel.filter(|_| downloaded > 0 && (timed_out || *attempt >= MAX_RESUME_ATTEMPTS))
    {
        let event = |stage| DesktopInstallProgress {
            stage,
            downloaded_bytes: downloaded,
            total_bytes: total,
        };
        token
            .wait_for_resume(|| progress(event("interrupted")))
            .await?;
        progress(event("downloading"));
        *attempt = 0;
    } else {
        if *attempt >= MAX_RESUME_ATTEMPTS {
            return Err("download".into());
        }
        sleep_or_cancel(Duration::from_secs(1 << (*attempt).min(3)), cancel).await?;
        *attempt += 1;
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(super) async fn download_verified_file<F>(
    client: &reqwest::Client,
    url: &reqwest::Url,
    allowed_hosts: &[&str],
    expected: ExpectedPackage<'_>,
    dest_path: &Path,
    cancel: Option<&CancelToken>,
    mut on_progress: F,
) -> Result<u64, String>
where
    F: FnMut(DesktopInstallProgress),
{
    let ExpectedPackage {
        size: expected_size,
        sha256: expected_sha256,
    } = expected;
    let cap = expected_size
        .map(|s| s.clamp(4 * 1024 * 1024, MAX_PACKAGE_BYTES))
        .unwrap_or(MAX_PACKAGE_BYTES);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(dest_path)
        .map_err(|_| "download".to_owned())?;

    let mut downloaded = 0u64;
    let mut etag: Option<String> = None;
    let mut hasher = Sha256::new();
    let mut last_emit = Instant::now();
    let mut last_emitted_bytes = 0u64;

    let report = |downloaded_bytes| DesktopInstallProgress {
        stage: "downloading",
        downloaded_bytes,
        total_bytes: expected_size,
    };
    let mut attempt = 0;
    loop {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err("cancelled".to_owned());
        }
        let mut req = client
            .get(url.clone())
            .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .timeout(DOWNLOAD_TIMEOUT);
        if downloaded > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={downloaded}-"));
            if let Some(tag) = etag.as_deref() {
                req = req.header(reqwest::header::IF_RANGE, tag);
            }
        }

        let response = if let Some(token) = cancel {
            tokio::select! {
                biased;
                _ = token.cancelled() => return Err("cancelled".to_owned()),
                res = req.send() => res,
            }
        } else {
            req.send().await
        };
        let response = match response {
            Ok(response) => response,
            Err(err) => {
                retry_download(
                    &mut attempt,
                    err.is_timeout(),
                    downloaded,
                    expected_size,
                    cancel,
                    &mut on_progress,
                )
                .await?;
                continue;
            }
        };

        let is_https = response.url().scheme() == "https";
        let is_loopback_http = cfg!(test)
            && response.url().scheme() == "http"
            && matches!(response.url().host_str(), Some("127.0.0.1" | "localhost"));
        if !(is_https || is_loopback_http) || !host_matches(response.url(), allowed_hosts) {
            return Err("download".to_owned());
        }

        let status = response.status();
        if status.is_client_error() && status != reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            return Err("download".to_owned());
        }

        if downloaded == 0 {
            if status != reqwest::StatusCode::OK {
                retry_download(
                    &mut attempt,
                    false,
                    downloaded,
                    expected_size,
                    cancel,
                    &mut on_progress,
                )
                .await?;
                continue;
            }
            if let Some(len) = response.content_length() {
                if let Some(exp) = expected_size {
                    if len != exp {
                        return Err("download".to_owned());
                    }
                } else if len > cap {
                    return Err("download".to_owned());
                }
            }
            etag = response
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
        } else if status == reqwest::StatusCode::PARTIAL_CONTENT {
            let Some(range_header) = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
            else {
                return Err("download".to_owned());
            };
            let Some((start, total)) = parse_content_range_start_total(range_header) else {
                return Err("download".to_owned());
            };
            if start != downloaded || expected_size.is_some_and(|exp| total != exp) {
                return Err("download".to_owned());
            }
        } else if status == reqwest::StatusCode::OK {
            file.seek(SeekFrom::Start(0))
                .map_err(|_| "download".to_owned())?;
            file.set_len(0).map_err(|_| "download".to_owned())?;
            downloaded = 0;
            hasher = Sha256::new();
            last_emitted_bytes = 0;
            on_progress(report(0));
            etag = response
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
        } else {
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                return Err("download".into());
            }
            retry_download(
                &mut attempt,
                false,
                downloaded,
                expected_size,
                cancel,
                &mut on_progress,
            )
            .await?;
            continue;
        }

        let mut resp = response;
        let mut stream_failed = false;
        let mut timed_out = false;
        loop {
            let next_chunk = if let Some(token) = cancel {
                tokio::select! {
                    biased;
                    _ = token.cancelled() => return Err("cancelled".to_owned()),
                    res = resp.chunk() => res,
                    _ = tokio::time::sleep(Duration::from_secs(30)), if downloaded > 0 => { timed_out = true; break; }
                }
            } else {
                resp.chunk().await
            };
            match next_chunk {
                Ok(Some(chunk)) => {
                    let next = downloaded.saturating_add(chunk.len() as u64);
                    if next > cap || expected_size.is_some_and(|exp| next > exp) {
                        return Err("download".to_owned());
                    }
                    file.write_all(&chunk).map_err(|_| "download".to_owned())?;
                    hasher.update(&chunk);
                    downloaded = next;
                    if downloaded.saturating_sub(last_emitted_bytes) >= 128 * 1024
                        || last_emit.elapsed() >= Duration::from_millis(150)
                    {
                        last_emit = Instant::now();
                        last_emitted_bytes = downloaded;
                        on_progress(report(downloaded));
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    stream_failed = true;
                    timed_out = err.is_timeout();
                    break;
                }
            }
        }

        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err("cancelled".to_owned());
        }
        if !stream_failed && !timed_out && expected_size.is_none_or(|exp| downloaded == exp) {
            break;
        }
        drop(resp);
        retry_download(
            &mut attempt,
            timed_out,
            downloaded,
            expected_size,
            cancel,
            &mut on_progress,
        )
        .await?;
    }

    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err("cancelled".to_owned());
    }
    if downloaded == 0 || expected_size.is_some_and(|exp| downloaded != exp) {
        return Err("download".to_owned());
    }
    file.sync_all().map_err(|_| "download".to_owned())?;
    on_progress(report(downloaded));

    if let Some(expected_hex) = expected_sha256 {
        let actual_hex = encode_hex_lower(&hasher.finalize());
        if !actual_hex.eq_ignore_ascii_case(expected_hex) {
            return Err("checksum".to_owned());
        }
    }
    Ok(downloaded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn valid_manifest_json() -> serde_json::Value {
        serde_json::json!({
            "schema_version": 1,
            "generated_at": "2026-12-03T08:41:00Z",
            "publisher_signature_verified": true,
            "packages": [
                {
                    "app": "codex",
                    "platform": "macos",
                    "architecture": "universal",
                    "format": "dmg",
                    "version": "26.1123.101703",
                    "filename": "varyai-codex-26.1123.101703-darwin-universal-6b159b59.dmg",
                    "size_bytes": 524750111u64,
                    "sha256": "6b159b596ff98a90674a7e3e321347c93f136cd14eb61837236c636131a15649",
                    "url": "https://s3.typex.im/varyai-agents/varyai-codex-26.1123.101703-darwin-universal-6b159b59.dmg",
                    "signature_verified": true,
                    "bundle_id": "com.openai.codex",
                    "team_id": "2DC432GLL2"
                },
                {
                    "app": "codex",
                    "platform": "windows",
                    "architecture": "license",
                    "format": "xml",
                    "version": "license",
                    "filename": "varyai-codex-license-c26569db.xml",
                    "size_bytes": 2621u64,
                    "sha256": "c26569dbc30c1f630d49a9bd305b6496b1a467319f495b21d1fc7919d3c0481a",
                    "url": "https://s3.typex.im/varyai-agents/varyai-codex-license-c26569db.xml",
                    "signature_verified": false
                },
                {
                    "app": "codex",
                    "platform": "windows",
                    "architecture": "x64",
                    "format": "msix",
                    "version": "26.1123.13983.0",
                    "filename": "varyai-codex-26.1123.13983.0-win32-x64-6eda3462.msix",
                    "size_bytes": 735827743u64,
                    "sha256": "6eda3462e5ac45cbe8b4f283464ab2d734f165e750ce36a516cc84cdc60c9ee1",
                    "url": "https://s3.typex.im/varyai-agents/varyai-codex-26.1123.13983.0-win32-x64-6eda3462.msix",
                    "signature_verified": true,
                    "msix_name": "OpenAI.Codex",
                    "publisher_id": "2p2nqsd0c76g0"
                },
                {
                    "app": "claude-desktop",
                    "platform": "macos",
                    "architecture": "universal",
                    "format": "dmg",
                    "version": "18.19841.1",
                    "filename": "varyai-claude-desktop-18.19841.1-darwin-universal-8f7cb6fa.dmg",
                    "size_bytes": 410384254u64,
                    "sha256": "8f7cb6fabf5239606576052a5e8480f00524398a36282aedf31135f50d088480",
                    "url": "https://s3.typex.im/varyai-agents/varyai-claude-desktop-18.19841.1-darwin-universal-8f7cb6fa.dmg",
                    "signature_verified": true,
                    "bundle_id": "com.anthropic.claudefordesktop",
                    "team_id": "Q6L2SF6YDW"
                },
                {
                    "app": "claude-desktop",
                    "platform": "windows",
                    "architecture": "arm64",
                    "format": "msix",
                    "version": "18.19841.1.0",
                    "filename": "varyai-claude-desktop-18.19841.1.0-win32-arm64-9304a7e2.msix",
                    "size_bytes": 306550339u64,
                    "sha256": "9304a7e29cc98c20a5d5afe2e87ee27b7a856a5f1ebce11cd01a2f35452b6c5c",
                    "url": "https://s3.typex.im/varyai-agents/varyai-claude-desktop-18.19841.1.0-win32-arm64-9304a7e2.msix",
                    "signature_verified": true,
                    "msix_name": "Claude",
                    "publisher_id": "pzs8sxrjxfjjc"
                }
            ]
        })
    }

    #[test]
    fn manifest_validation_enforces_official_identities_and_urls() {
        let valid_bytes = serde_json::to_vec(&valid_manifest_json()).unwrap();
        let manifest = parse_and_validate_manifest(&valid_bytes).expect("valid manifest");
        let codex_win = select_for_platform(&manifest, "codex", "windows", "x64").unwrap();
        assert_eq!(codex_win.main.version, "26.1123.13983.0");
        assert!(manifest.packages.iter().any(|p| p.app == "codex"
            && p.platform == "windows"
            && p.architecture == "license"
            && p.format == "xml"));
        assert_eq!(codex_win.main.format, "msix");
        let claude_mac =
            select_for_platform(&manifest, "claude-desktop", "macos", "arm64").unwrap();
        assert_eq!(claude_mac.main.version, "18.19841.1");
        assert_eq!(claude_mac.main.format, "dmg");

        let mut wrong_team = valid_manifest_json();
        wrong_team["packages"][0]["team_id"] = serde_json::json!("BADTEAM123");
        assert!(parse_and_validate_manifest(&serde_json::to_vec(&wrong_team).unwrap()).is_none());

        let mut wrong_pub = valid_manifest_json();
        wrong_pub["packages"][2]["publisher_id"] = serde_json::json!("wrongpub");
        assert!(parse_and_validate_manifest(&serde_json::to_vec(&wrong_pub).unwrap()).is_none());

        let mut query_url = valid_manifest_json();
        query_url["packages"][0]["url"] = serde_json::json!(
            "https://s3.typex.im/varyai-agents/varyai-codex-26.1123.101703-darwin-universal-6b159b59.dmg?x=1"
        );
        assert!(parse_and_validate_manifest(&serde_json::to_vec(&query_url).unwrap()).is_none());
    }

    #[tokio::test]
    async fn download_verified_file_resumes_truncated_stream_and_verifies_sha256() {
        let payload = b"synthetic-agent-installer-payload-0123456789abcdef".repeat(256);
        let expected_sha = encode_hex_lower(&Sha256::digest(&payload));
        let split_at = payload.len() / 2;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_payload = payload.clone();
        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                let req_text = String::from_utf8_lossy(&buf[..n]);
                if attempt == 0 {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                        server_payload.len()
                    );
                    socket.write_all(header.as_bytes()).await.unwrap();
                    socket.write_all(&server_payload[..split_at]).await.unwrap();
                    // Close early to simulate mid-stream TLS drop.
                } else {
                    assert!(
                        req_text.contains(&format!("range: bytes={split_at}-"))
                            || req_text.contains(&format!("Range: bytes={split_at}-"))
                    );
                    let header = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                        split_at,
                        server_payload.len() - 1,
                        server_payload.len(),
                        server_payload.len() - split_at
                    );
                    socket.write_all(header.as_bytes()).await.unwrap();
                    socket.write_all(&server_payload[split_at..]).await.unwrap();
                }
            }
        });

        let client = reqwest::Client::new();
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("installer.bin");
        let url = reqwest::Url::parse(&format!("http://127.0.0.1:{}/installer.bin", addr.port()))
            .unwrap();
        let mut last_progress = 0u64;
        let bytes = download_verified_file(
            &client,
            &url,
            &["127.0.0.1"],
            ExpectedPackage {
                size: Some(payload.len() as u64),
                sha256: Some(&expected_sha),
            },
            &dest,
            None,
            |event| last_progress = event.downloaded_bytes,
        )
        .await
        .expect("resumed download succeeds");
        server.await.unwrap();
        assert_eq!(bytes, payload.len() as u64);
        assert_eq!(last_progress, payload.len() as u64);
        assert_eq!(std::fs::read(&dest).unwrap(), payload);

        // Wrong SHA-256 fails with "checksum".
        let listener2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let body2 = payload.clone();
        tokio::spawn(async move {
            let (mut socket, _) = listener2.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body2.len()
            );
            socket.write_all(header.as_bytes()).await.unwrap();
            socket.write_all(&body2).await.unwrap();
        });
        let dest2 = temp.path().join("bad.bin");
        let url2 =
            reqwest::Url::parse(&format!("http://127.0.0.1:{}/bad.bin", addr2.port())).unwrap();
        let err = download_verified_file(
            &client,
            &url2,
            &["127.0.0.1"],
            ExpectedPackage {
                size: Some(payload.len() as u64),
                sha256: Some(&"0".repeat(64)),
            },
            &dest2,
            None,
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err, "checksum");
    }

    #[tokio::test]
    async fn stopping_an_interrupted_install_wakes_the_waiter_and_prevents_resume() {
        let token = CancelToken::new();
        assert!(!token.resume());
        let result = token.wait_for_resume(|| assert!(token.cancel())).await;
        assert_eq!(result, Err("cancelled".into()));
        assert!(!token.resume());
    }

    #[tokio::test]
    async fn timed_out_install_waits_for_resume_and_requests_only_the_missing_bytes() {
        assert_resume_after_timeout(true).await;
    }

    #[tokio::test]
    async fn resume_replaces_the_partial_file_when_the_server_ignores_range() {
        assert_resume_after_timeout(false).await;
    }

    async fn assert_resume_after_timeout(supports_range: bool) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = reqwest::Url::parse(&format!(
            "http://{}/package",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("package");
        let token = CancelToken::new();
        let client = reqwest::Client::builder()
            .no_proxy()
            .read_timeout(Duration::from_millis(200))
            .build()
            .unwrap();
        let digest = encode_hex_lower(&Sha256::digest(b"abcdefgh"));
        let (paused, wait_paused) = tokio::sync::oneshot::channel();
        let mut paused = Some(paused);
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(socket.read(&mut [0; 1024]).await.unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nETag: \"v1\"\r\n\r\nabcd")
                .await
                .unwrap();
            wait_paused.await.unwrap();
            assert_eq!(std::fs::read(&dest).unwrap(), b"abcd");
            assert!(
                tokio::time::timeout(Duration::from_millis(40), listener.accept())
                    .await
                    .is_err()
            );
            assert!(token.resume());
            assert!(!token.resume());
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 2048];
            let size = socket.read(&mut buf).await.unwrap();
            let headers = String::from_utf8_lossy(&buf[..size]).to_ascii_lowercase();
            assert!(headers.contains("range: bytes=4-\r\n"));
            assert!(headers.contains("if-range: \"v1\"\r\n"));
            let response: &[u8] = if supports_range {
                b"HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nContent-Range: bytes 4-7/8\r\n\r\nefgh"
            } else {
                b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nabcdefgh"
            };
            socket.write_all(response).await.unwrap();
        };
        let mut restarted = false;
        let download = download_verified_file(
            &client,
            &url,
            &["127.0.0.1"],
            ExpectedPackage {
                size: Some(8),
                sha256: Some(&digest),
            },
            &dest,
            Some(&token),
            |event| {
                restarted |= event.stage == "downloading" && event.downloaded_bytes == 0;
                if event.stage == "interrupted" {
                    assert_eq!((event.downloaded_bytes, event.total_bytes), (4, Some(8)));
                    paused.take().unwrap().send(()).unwrap();
                }
            },
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            let (result, ()) = tokio::join!(download, server);
            assert_eq!(result, Ok(8));
        })
        .await
        .unwrap();
        assert_eq!(restarted, !supports_range);
        assert_eq!(std::fs::read(dest).unwrap(), b"abcdefgh");
    }

    #[tokio::test]
    async fn download_verified_file_cancels_in_flight_stream_immediately() {
        assert_stalled_download_cancels(true).await;
    }

    #[tokio::test]
    async fn download_verified_file_cancels_while_waiting_for_headers_at_zero_bytes() {
        assert_stalled_download_cancels(false).await;
    }

    async fn assert_stalled_download_cancels(send_body: bool) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("stalled.bin");
        let url = reqwest::Url::parse(&format!("http://{addr}/stalled.bin")).unwrap();
        let token = CancelToken::new();
        let (progress_tx, progress_rx) = tokio::sync::oneshot::channel();
        let mut progress_tx = Some(progress_tx);
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(socket.read(&mut [0; 1024]).await.unwrap() > 0);
            if send_body {
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\n\r\n")
                    .await
                    .unwrap();
                socket.write_all(&vec![0; 128 * 1024]).await.unwrap();
                progress_rx.await.unwrap();
            }
            assert!(token.cancel());
            done_rx.await.unwrap(); // Keep the socket open until cancellation returns.
        };
        let download = async {
            let result = download_verified_file(
                &client,
                &url,
                &["127.0.0.1"],
                ExpectedPackage {
                    size: Some(1048576),
                    sha256: None,
                },
                &dest,
                Some(&token),
                |event| {
                    if event.downloaded_bytes > 0 {
                        if let Some(tx) = progress_tx.take() {
                            tx.send(()).unwrap();
                        }
                    }
                },
            )
            .await;
            assert_eq!(result, Err("cancelled".into()));
            done_tx.send(()).unwrap();
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(server, download);
        })
        .await
        .expect("cancellation must interrupt the pending network read");
        assert_eq!(dest.metadata().unwrap().len() > 0, send_body);
    }
}

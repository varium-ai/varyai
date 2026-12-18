use super::*;

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdateProgress {
    pub stage: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn update_stage(channel: &Option<tauri::ipc::Channel<DesktopUpdateProgress>>, stage: &'static str) {
    if let Some(channel) = channel {
        let _ = channel.send(DesktopUpdateProgress {
            stage,
            downloaded_bytes: 0,
            total_bytes: None,
        });
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn update_download(
    channel: &Option<tauri::ipc::Channel<DesktopUpdateProgress>>,
    progress: DesktopInstallProgress,
) {
    if let Some(channel) = channel {
        let _ = channel.send(DesktopUpdateProgress {
            stage: progress.stage,
            downloaded_bytes: progress.downloaded_bytes,
            total_bytes: progress.total_bytes,
        });
    }
}
#[cfg(any(target_os = "macos", test))]
use base64::Engine;
#[cfg(any(target_os = "macos", test))]
use sha2::{Digest, Sha256, Sha512};

#[derive(Debug)]
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub(super) struct Release {
    pub version: String,
    #[cfg(any(target_os = "macos", test))]
    pub url: reqwest::Url,
    sha512: Option<String>,
    sha256: Option<String>,
    #[cfg(any(target_os = "macos", test))]
    allowed_host: Option<String>,
    #[cfg(any(target_os = "macos", test))]
    size_bytes: Option<u64>,
}

fn trusted_hosts_for(app: &str) -> Option<&'static [&'static str]> {
    match app {
        "claude-desktop" => Some(&["downloads.claude.ai"]),
        "workbuddy" => Some(&["download.codebuddy.cn", "download.codebuddy.ai"]),
        "qoder" => Some(&["static.qoder.com.cn"]),
        "doubaowork" => Some(&["lf9-apk.ugapk.cn", "lf6-apk.ugapk.cn", "lf3-apk.ugapk.cn"]),
        "trae" => Some(&["lf-cdn.trae.com.cn"]),
        "trae-intl" => Some(&["lf-cdn.trae.ai", "lf-static.traecdn.us"]),
        "kimi" => Some(&["code.kimi.com", "cdn.kimi.com"]),
        "zcode" => Some(&["cdn-zcode.z.ai", "cdn.codegeex.cn"]),
        "deepseek-harness" => Some(&["download.deepseek.com"]),
        _ => None,
    }
}

fn trusted_url(app: &str, raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    let hosts = trusted_hosts_for(app)?;
    (url.scheme() == "https"
        && hosts.contains(&url.host_str()?)
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn release(app: &str, version: &str, url: &str) -> Option<Release> {
    let version = agent_versions::version_number(version)?;
    let url = trusted_url(app, url)?;
    (url.path().ends_with(".zip") || url.path().ends_with(".dmg")).then_some(Release {
        version,
        #[cfg(any(target_os = "macos", test))]
        url,
        sha512: None,
        sha256: None,
        #[cfg(any(target_os = "macos", test))]
        allowed_host: None,
        #[cfg(any(target_os = "macos", test))]
        size_bytes: None,
    })
}

async fn response_text(mut response: reqwest::Response) -> Option<String> {
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).ok()
}

async fn get_text(client: &reqwest::Client, url: &str) -> Option<String> {
    response_text(
        client
            .get(url)
            .timeout(LATEST_PROBE_TIMEOUT)
            .send()
            .await
            .ok()?,
    )
    .await
}

fn yaml_release(app: &str, base: &str, text: &str, arch: &str) -> Option<Release> {
    let data: serde_yaml::Value = serde_yaml::from_str(text).ok()?;
    // TRAE's build version differs from its displayed product version.
    let version = data
        .get("appVersion")
        .or_else(|| data.get("version"))?
        .as_str()?;
    let base = reqwest::Url::parse(base).ok()?;
    let file = data.get("files")?.as_sequence()?.iter().find(|file| {
        file.get("url").and_then(|v| v.as_str()).is_some_and(|url| {
            url.ends_with(".zip") && (url.contains(arch) || url.contains("universal"))
        })
    })?;
    let url = base.join(file.get("url")?.as_str()?).ok()?;
    let mut result = release(app, version, url.as_str())?;
    result.sha512 = Some(file.get("sha512")?.as_str()?.to_owned());
    Some(result)
}

fn json_release(app: &str, text: &str) -> Option<Release> {
    let data: serde_json::Value = serde_json::from_str(text).ok()?;
    match app {
        "claude-desktop" => {
            let current = data.get("currentRelease")?.as_str()?;
            let update = data
                .get("releases")?
                .as_array()?
                .iter()
                .find(|entry| entry.get("version").and_then(|v| v.as_str()) == Some(current))?
                .get("updateTo")?;
            release(app, current, update.get("url")?.as_str()?)
        }
        "workbuddy" => {
            let mut result = release(
                app,
                data.get("productVersion")
                    .or_else(|| data.get("version"))?
                    .as_str()?,
                data.get("url")?.as_str()?,
            )?;
            result.sha256 = data
                .get("sha256hash")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
            Some(result)
        }
        _ => None,
    }
}

fn doubao_release(text: &str) -> Option<Release> {
    let data: serde_json::Value = serde_json::from_str(text).ok()?;
    let url = data.pointer("/data/download_url")?.as_str()?;
    let url = trusted_url("doubaowork", url)?;
    // The Work distribution has a different identity from the standard Doubao app.
    let encoded = url.path().split('/').collect::<Vec<_>>();
    let position = encoded
        .iter()
        .position(|part| *part == "doubao_work_desktop")?;
    let value: u64 = encoded.get(position + 1)?.parse().ok()?;
    let version = format!(
        "{}.{}.{}",
        value / 1_000_000,
        value / 1_000 % 1_000,
        value % 1_000
    );
    release("doubaowork", &version, url.as_str())
}

fn zcode_release(text: &str, arch: &str) -> Option<Release> {
    let pattern = format!(
        r#"https://cdn-zcode\.z\.ai/zcode/electron/releases/(\d+\.\d+\.\d+)/macos-{arch}/ZCode-[^"\s<>]+\.dmg"#
    );
    let regex = Regex::new(&pattern).ok()?;
    let captures = regex.captures(text)?;
    release(
        "zcode",
        captures.get(1)?.as_str(),
        captures.get(0)?.as_str(),
    )
}

pub(super) async fn latest(client: &reqwest::Client, app: &str, arch: &str) -> Option<Release> {
    if matches!(app, "claude-desktop" | "codex") {
        if let Some(platform) = agent_packages::current_platform() {
            if let Some(manifest) = agent_packages::fetch_manifest(client).await {
                if let Some(resolved) =
                    agent_packages::select_for_platform(&manifest, app, platform, arch)
                {
                    if let Ok(url) = reqwest::Url::parse(&resolved.main.url) {
                        if !url.has_host() {
                            return None;
                        }
                        return Some(Release {
                            version: resolved.main.version,
                            #[cfg(any(target_os = "macos", test))]
                            allowed_host: url.host_str().map(str::to_owned),
                            #[cfg(any(target_os = "macos", test))]
                            url,
                            sha512: None,
                            sha256: Some(resolved.main.sha256),
                            #[cfg(any(target_os = "macos", test))]
                            size_bytes: Some(resolved.main.size_bytes),
                        });
                    }
                }
            }
        }
    }
    match app {
        "deepseek-harness" if arch == "arm64" => {
            let url = "https://download.deepseek.com/dsh-desk/feeds/mac-arm64/nightly-mac.yml";
            yaml_release(app, url, &get_text(client, url).await?, arch)
        }
        "qoder" | "kimi" => {
            let url = if app == "qoder" {
                "https://static.qoder.com.cn/qoder-app/releases/latest-mac.yml"
            } else {
                "https://code.kimi.com/kimi-code/desktop/latest-mac.yml"
            };
            yaml_release(app, url, &get_text(client, url).await?, arch)
        }
        "claude-desktop" => json_release(
            app,
            &get_text(
                client,
                "https://downloads.claude.ai/releases/darwin/universal/RELEASES.json",
            )
            .await?,
        ),
        "workbuddy" => {
            let url = format!(
                "https://www.workbuddy.cn/v2/update?platform=workbuddy-darwin-{arch}&version=0.0.0"
            );
            json_release(app, &get_text(client, &url).await?)
        }
        "trae-intl" => {
            let data: serde_json::Value = serde_json::from_str(
                &get_text(
                    client,
                    "https://api.trae.ai/icube/api/v1/native/version/trae/latest",
                )
                .await?,
            )
            .ok()?;
            let versions = data.pointer("/data/manifest/darwin/versions")?.as_array()?;
            let arch = if arch == "arm64" { "apple" } else { "intel" };
            let entry = ["va", "sg", "usttp"].into_iter().find_map(|region| {
                versions
                    .iter()
                    .find(|entry| entry["region"] == region && entry["arch"] == arch)
            })?;
            release(app, entry["version"].as_str()?, entry["url"].as_str()?)
        }
        "trae" => {
            let url = "https://api.trae.com.cn/icube/api/v1/package/check_update?pid=7409949320595642651&branch=release_desktop_yoma_cn&buildId=0&platform=mac&packageType=stable_cn&appVersion=0.0.0&buildVersion=0.0.0&mid=varyai-update-check&productCode=TRAE";
            let data: serde_json::Value =
                serde_json::from_str(&get_text(client, url).await?).ok()?;
            let base = data
                .pointer("/data/manifest/darwin/urls")?
                .as_array()?
                .iter()
                .find(|entry| entry.get("region").and_then(|v| v.as_str()) == Some("cn"))?
                .get("url")?
                .as_str()?;
            // Validate the server-selected origin before making the second request.
            trusted_url(app, base)?;
            let url = format!("{base}/latest_{arch}");
            yaml_release(app, &url, &get_text(client, &url).await?, arch)
        }
        "doubaowork" => {
            // Anonymous public download metadata used by the publisher's Work landing page.
            let response = client.post("https://99uri.com/ug/pc/landpage_click")
                .timeout(LATEST_PROBE_TIMEOUT)
                .json(&serde_json::json!({"type":1,"os":"mac","content":"{\"surl_token\":\"NwGQs\",\"web_url\":\"https%3A%2F%2Fwww.doubao.com%2Fwork\"}"}))
                .send().await.ok()?;
            doubao_release(&response_text(response).await?)
        }
        "zcode" => zcode_release(
            &get_text(client, "https://zcode.z.ai/en/docs/install").await?,
            arch,
        ),
        _ => None,
    }
}

#[cfg(any(target_os = "macos", test))]
fn verify_digests(sha512: &[u8], sha256: &[u8], release: &Release) -> bool {
    release.sha512.as_ref().is_none_or(|expected| {
        base64::engine::general_purpose::STANDARD.encode(sha512) == *expected
    }) && release.sha256.as_ref().is_none_or(|expected| {
        sha256
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
            .eq_ignore_ascii_case(expected)
    })
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(any(target_os = "macos", test))]
fn wait_for_update_exit(
    mut still_running: impl FnMut() -> bool,
    timeout: std::time::Duration,
    mut wait: impl FnMut(std::time::Duration),
) -> Result<(), String> {
    let start = std::time::Instant::now();
    while still_running() {
        if start.elapsed() >= timeout {
            return Err("running".into());
        }
        wait(std::time::Duration::from_millis(100));
    }
    Ok(())
}

static ACTIVE_DESKTOP_INSTALLS: Lazy<
    std::sync::Mutex<HashMap<String, agent_packages::CancelToken>>,
> = Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

#[cfg(any(target_os = "macos", target_os = "windows", test))]
struct DesktopInstallCancelGuard {
    app: String,
    token: agent_packages::CancelToken,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl DesktopInstallCancelGuard {
    fn register(app: &str) -> Self {
        let token = agent_packages::CancelToken::new();
        let mut guard = match ACTIVE_DESKTOP_INSTALLS.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(app.to_owned(), token.clone());
        Self {
            app: app.to_owned(),
            token,
        }
    }

    fn token(&self) -> &agent_packages::CancelToken {
        &self.token
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl Drop for DesktopInstallCancelGuard {
    fn drop(&mut self) {
        let mut guard = match ACTIVE_DESKTOP_INSTALLS.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard
            .get(&self.app)
            .is_some_and(|current| current.ptr_eq(&self.token))
        {
            guard.remove(&self.app);
        }
    }
}

pub(super) fn cancel_desktop_agent_install(app: String) -> Result<bool, String> {
    signal_desktop_install(app, agent_packages::CancelToken::cancel)
}

pub(super) fn resume_desktop_agent_install(app: String) -> Result<bool, String> {
    signal_desktop_install(app, agent_packages::CancelToken::resume)
}

fn signal_desktop_install(
    app: String,
    signal: fn(&agent_packages::CancelToken) -> bool,
) -> Result<bool, String> {
    let guard = match ACTIVE_DESKTOP_INSTALLS.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    Ok(guard.get(&app).is_some_and(signal))
}

pub(super) async fn install_desktop_agent(
    app: String,
    on_progress: tauri::ipc::Channel<DesktopInstallProgress>,
) -> Result<(), String> {
    if !matches!(app.as_str(), "claude-desktop" | "codex") {
        return Err("unsupported".to_owned());
    }
    #[cfg(target_os = "macos")]
    {
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _guard = TOOL_LIFECYCLE.reserve(&[&app])?;
            let cancel_guard = DesktopInstallCancelGuard::register(&app);
            macos::install(&runtime, &app, &on_progress, cancel_guard.token())
        })
        .await
        .map_err(|_| "failed".to_owned())?
    }
    #[cfg(target_os = "windows")]
    {
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _guard = TOOL_LIFECYCLE.reserve(&[&app])?;
            let cancel_guard = DesktopInstallCancelGuard::register(&app);
            windows::install(&runtime, &app, &on_progress, cancel_guard.token())
        })
        .await
        .map_err(|_| "failed".to_owned())?
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, on_progress);
        Err("unsupported".to_owned())
    }
}

pub(super) async fn update_desktop_agent(
    app: String,
    on_progress: Option<tauri::ipc::Channel<DesktopUpdateProgress>>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _guard = TOOL_LIFECYCLE.reserve(&[&app])?;
            macos::update(&runtime, &app, &on_progress)
        })
        .await
        .map_err(|_| "failed".to_owned())?
    }
    #[cfg(target_os = "windows")]
    {
        if !matches!(app.as_str(), "claude-desktop" | "codex") {
            return Err("unsupported".to_owned());
        }
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _guard = TOOL_LIFECYCLE.reserve(&[&app])?;
            windows::update(&runtime, &app, &on_progress)
        })
        .await
        .map_err(|_| "failed".to_owned())?
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, on_progress);
        Err("unsupported".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_progress_is_optional_and_delivery_failure_is_observational() {
        update_stage(&None, "checking");
        update_download(
            &None,
            DesktopInstallProgress {
                stage: "downloading",
                downloaded_bytes: 128,
                total_bytes: Some(256),
            },
        );
        let failed = Some(tauri::ipc::Channel::new(|_| {
            Err(tauri::Error::Anyhow(anyhow::anyhow!(
                "synthetic channel closed"
            )))
        }));
        update_stage(&failed, "installing");
        let serialized = serde_json::to_value(DesktopUpdateProgress {
            stage: "downloading",
            downloaded_bytes: 128,
            total_bytes: Some(256),
        })
        .unwrap();
        assert_eq!(
            serialized,
            serde_json::json!({"stage":"downloading","downloadedBytes":128,"totalBytes":256})
        );
    }

    #[test]
    fn update_exit_wait_observes_process_exit_and_retains_unknown_live_processes() {
        let mut checks = 0;
        let mut waits = 0;
        assert_eq!(
            wait_for_update_exit(
                || {
                    checks += 1;
                    checks < 3
                },
                std::time::Duration::from_secs(1),
                |_| waits += 1
            ),
            Ok(())
        );
        assert_eq!(checks, 3);
        assert_eq!(waits, 2);
        assert_eq!(
            wait_for_update_exit(
                || true,
                std::time::Duration::ZERO,
                |_| panic!("expired wait must not sleep")
            ),
            Err("running".into())
        );
        assert_eq!(
            wait_for_update_exit(
                || false,
                std::time::Duration::ZERO,
                |_| panic!("exited process must not sleep")
            ),
            Ok(())
        );
    }

    #[test]
    fn deepseek_desktop_feed_preserves_prerelease_and_architecture() {
        let text = "version: 0.2.2-rc.1\nfiles:\n - {url: 'https://download.deepseek.com/dsh-desk/bin/mac-arm64/deepseek-harness-0.2.2-rc.1-mac-arm64.zip', sha512: synthetic}";
        let release = yaml_release(
            "deepseek-harness",
            "https://download.deepseek.com/dsh-desk/feeds/mac-arm64/nightly-mac.yml",
            text,
            "arm64",
        )
        .unwrap();
        assert_eq!(release.version, "0.2.2-rc.1");
        assert!(yaml_release(
            "deepseek-harness",
            "https://download.deepseek.com/",
            text,
            "x64"
        )
        .is_none());
        assert!(trusted_url(
            "deepseek-harness",
            "https://download.deepseek.com.evil.test/app.zip"
        )
        .is_none());
    }

    #[test]
    fn publisher_urls_reject_spoofed_hosts_credentials_and_local_feeds() {
        for url in [
            "http://code.kimi.com/a.zip",
            "https://code.kimi.com.evil.test/a.zip",
            "https://user@code.kimi.com/a.zip",
            "http://localhost:8081/a.zip",
            "https://code.kimi.com:8443/a.zip",
        ] {
            assert!(trusted_url("kimi", url).is_none());
        }
        assert!(trusted_url("kimi", "https://code.kimi.com/kimi-code/desktop/a.zip").is_some());
        assert!(trusted_url("unknown", "https://code.kimi.com/a.zip").is_none());
    }

    #[test]
    fn kimi_download_redirect_accepts_only_its_official_https_cdn() {
        assert!(trusted_url(
            "kimi",
            "https://cdn.kimi.com/kimi-code/desktop/binaries/1.3.0/KimiCode-1.3.0-mac-arm64.zip"
        )
        .is_some());
        for url in [
            "http://cdn.kimi.com/app.zip",
            "https://cdn.kimi.com.evil.test/app.zip",
            "https://user@cdn.kimi.com/app.zip",
            "https://cdn.kimi.com:8443/app.zip",
            "https://cdn.kimi.com/app.zip#fragment",
        ] {
            assert!(trusted_url("kimi", url).is_none());
        }
        assert!(trusted_url("qoder", "https://cdn.kimi.com/app.zip").is_none());
    }

    #[test]
    fn yaml_selects_cpu_architecture_and_trae_product_version() {
        let text = "appVersion: 3.4.9\nversion: 2.3.97430\nfiles:\n - {url: intel-x64.zip, sha512: a}\n - {url: trae-arm64.zip, sha512: b}";
        let release = yaml_release(
            "trae",
            "https://lf-cdn.trae.com.cn/releases/latest",
            text,
            "arm64",
        )
        .unwrap();
        assert_eq!(release.version, "3.4.9");
        assert!(release.url.path().ends_with("trae-arm64.zip"));
        assert!(yaml_release("trae", "https://lf-cdn.trae.com.cn/", text, "riscv").is_none());
        assert!(yaml_release(
            "trae",
            "https://lf-cdn.trae.com.cn/",
            &text
                .replace("sha512: b", "other: b")
                .replace("intel-x64.zip", "intel-arm64.dmg"),
            "arm64"
        )
        .is_none());
    }

    #[test]
    fn doubao_work_is_distinct_from_standard_doubao() {
        let text = r#"{"data":{"download_url":"https://lf9-apk.ugapk.cn/package/pc/doubao_work_desktop/2034004/work.dmg"}}"#;
        assert_eq!(doubao_release(text).unwrap().version, "2.34.4");
        assert!(doubao_release(&text.replace("doubao_work_desktop", "doubao_desktop")).is_none());
    }

    #[test]
    fn checksum_failure_is_not_accepted() {
        let mut info = release("kimi", "1.1.4", "https://code.kimi.com/a.zip").unwrap();
        info.sha512 = Some(
            base64::engine::general_purpose::STANDARD.encode(Sha512::digest(b"synthetic artifact")),
        );
        assert!(verify_digests(
            &Sha512::digest(b"synthetic artifact"),
            &Sha256::digest(b"synthetic artifact"),
            &info
        ));
        assert!(!verify_digests(
            &Sha512::digest(b"changed artifact"),
            &Sha256::digest(b"changed artifact"),
            &info
        ));
    }

    #[test]
    fn json_publishers_select_current_release_and_normalize_bundle_versions() {
        let claude = r#"{"currentRelease":"4.29.0","releases":[{"version":"4.28.0"},{"version":"4.29.0","updateTo":{"url":"https://downloads.claude.ai/releases/Claude.zip"}}]}"#;
        assert_eq!(
            json_release("claude-desktop", claude).unwrap().version,
            "4.29.0"
        );
        let buddy = r#"{"productVersion":"5.3.14.36279234","url":"https://download.codebuddy.cn/workbuddy/app.zip"}"#;
        assert_eq!(json_release("workbuddy", buddy).unwrap().version, "5.3.14");
    }

    #[test]
    fn cancel_desktop_agent_install_signals_active_token_and_ignores_idle_apps() {
        assert_eq!(cancel_desktop_agent_install("codex".into()), Ok(false));
        let guard = DesktopInstallCancelGuard::register("codex");
        assert!(!guard.token().is_cancelled());
        let other = DesktopInstallCancelGuard::register("claude-desktop");
        assert_eq!(cancel_desktop_agent_install("codex".into()), Ok(true));
        assert!(guard.token().is_cancelled());
        assert_eq!(guard.token().finish_download(), Err("cancelled".into()));
        assert!(!other.token().is_cancelled());
        assert_eq!(other.token().finish_download(), Ok(()));
        assert_eq!(
            cancel_desktop_agent_install("claude-desktop".into()),
            Ok(false)
        );
        // A stale guard must not unregister a newer attempt for the same row.
        let retry = DesktopInstallCancelGuard::register("codex");
        drop(guard);
        assert_eq!(cancel_desktop_agent_install("codex".into()), Ok(true));
        assert!(retry.token().is_cancelled());
        drop(retry);
        assert_eq!(cancel_desktop_agent_install("codex".into()), Ok(false));
    }
}

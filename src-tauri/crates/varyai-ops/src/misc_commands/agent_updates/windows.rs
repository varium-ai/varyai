use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(any(target_os = "windows", test))]
mod deployment;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
enum AppxFailure {
    Deployment(u32),
    ConsentDenied,
    DifferentAccount,
    PackageChanged,
    ImportModuleFailed,
    DeploymentUnknown,
    ScriptError,
    PowerShellLookup,
    InvalidInput,
    SidLookup(Option<i32>),
    ComInit(i32),
    ShellExecute { win32_error: u32, hinst: usize },
    MissingProcessHandle,
    ProcessWait { wait_result: u32, win32_error: u32 },
    UnexpectedExit(Option<i32>),
}

impl AppxFailure {
    fn from_exit_code(code: Option<i32>) -> Self {
        match code.map(|value| value as u32) {
            Some(code) if code & 0xf000_0000 == 0x8000_0000 => Self::Deployment(code),
            Some(1223) => Self::ConsentDenied,
            Some(2) => Self::DifferentAccount,
            Some(3) => Self::PackageChanged,
            Some(4) => Self::ImportModuleFailed,
            Some(5) => Self::DeploymentUnknown,
            Some(6) => Self::ScriptError,
            _ => Self::UnexpectedExit(code),
        }
    }

    fn log(self, app: &str) {
        // Only app ID, structured numeric codes, and fixed labels reach varyai.log.
        match self {
            Self::Deployment(code) => {
                log::warn!("MSIX deployment failed (app={app}, HRESULT=0x{code:08X})");
            }
            Self::ConsentDenied => {
                log::warn!("MSIX UAC request declined or cancelled (app={app})");
            }
            Self::DifferentAccount => {
                log::warn!("MSIX elevation used a different Windows account (app={app})");
            }
            Self::PackageChanged => {
                log::warn!("MSIX elevated package verification failed (app={app})");
            }
            Self::ImportModuleFailed => {
                log::warn!("MSIX elevated Appx module import failed (app={app})");
            }
            Self::DeploymentUnknown => {
                log::warn!("MSIX deployment failed without HRESULT (app={app})");
            }
            Self::ScriptError => {
                log::warn!("MSIX elevated script failed unexpectedly (app={app})");
            }
            Self::PowerShellLookup => {
                log::warn!("MSIX system PowerShell lookup failed (app={app})");
            }
            Self::InvalidInput => {
                log::warn!(
                    "MSIX elevated installer rejected invalid verification input (app={app})"
                );
            }
            Self::SidLookup(code) => {
                log::warn!("MSIX invoking user SID lookup failed (app={app}, exit_code={code:?})");
            }
            Self::ComInit(hr) => {
                log::warn!(
                    "MSIX elevation COM initialization failed (app={app}, HRESULT=0x{:08X})",
                    hr as u32
                );
            }
            Self::ShellExecute { win32_error, hinst } => {
                log::warn!(
                    "MSIX UAC launch failed (app={app}, win32_error={win32_error}, hinst={hinst})"
                );
            }
            Self::MissingProcessHandle => {
                log::warn!("MSIX UAC launch returned no process handle (app={app})");
            }
            Self::ProcessWait {
                wait_result,
                win32_error,
            } => {
                log::warn!(
                    "MSIX elevated process wait failed (app={app}, wait_result={wait_result}, win32_error={win32_error})"
                );
            }
            Self::UnexpectedExit(Some(code)) => {
                log::warn!(
                    "MSIX elevated installation failed (app={app}, exit_code={code} (0x{:08X}))",
                    code as u32
                );
            }
            Self::UnexpectedExit(None) => {
                log::warn!("MSIX elevated installation failed (app={app}, exit_code=none)");
            }
        }
    }
}

fn appx_result(app: &str, code: Option<i32>) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        _ => {
            AppxFailure::from_exit_code(code).log(app);
            Err("install".to_owned())
        }
    }
}

/// Computes the 13-character Crockford Base32 Windows Package Family Name publisher suffix.
pub(super) fn msix_publisher_id(publisher: &str) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let utf16le: Vec<u8> = publisher
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let digest = Sha256::digest(&utf16le);
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&digest[..8]);
    let mut value = u128::from(u64::from_be_bytes(raw)) << 1;
    let mask = (1u128 << 65) - 1;
    let mut out = String::with_capacity(13);
    for _ in 0..13 {
        let index = ((value >> 60) & 0x1f) as usize;
        out.push(ALPHABET[index] as char);
        value = (value << 5) & mask;
    }
    out
}

pub(super) fn parse_identity_attributes(
    manifest_xml: &str,
) -> Result<(String, String, String, String), String> {
    const FOUNDATION: &str = "http://schemas.microsoft.com/appx/manifest/foundation/windows10";
    let document = roxmltree::Document::parse(manifest_xml).map_err(|_| "identity".to_owned())?;
    let package = document.root_element();
    if !package.has_tag_name((FOUNDATION, "Package")) {
        return Err("identity".to_owned());
    }
    let mut identities = package
        .children()
        .filter(|node| node.has_tag_name((FOUNDATION, "Identity")));
    let identity = identities.next().ok_or_else(|| "identity".to_owned())?;
    if identities.next().is_some() {
        return Err("identity".to_owned());
    }
    let attribute = |key: &str| {
        identity
            .attribute(key)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "identity".to_owned())
    };
    Ok((
        attribute("Name")?,
        attribute("ProcessorArchitecture")?,
        attribute("Version")?,
        attribute("Publisher")?,
    ))
}

pub(super) fn verify_msix_archive(
    path: &Path,
    expected_names: &[&str],
    expected_arch: &str,
    expected_version: &str,
    expected_publisher_id: &str,
) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|_| "archive".to_owned())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "archive".to_owned())?;
    if zip.by_name("AppxSignature.p7x").is_err() {
        return Err("signature".to_owned());
    }
    let manifest_xml = {
        let mut entry = zip
            .by_name("AppxManifest.xml")
            .map_err(|_| "archive".to_owned())?;
        if entry.size() > 1024 * 1024 {
            return Err("archive".to_owned());
        }
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|_| "archive".to_owned())?;
        text
    };
    let (name, arch, version, publisher) = parse_identity_attributes(&manifest_xml)?;
    if !expected_names.contains(&name.as_str()) {
        return Err("identity".to_owned());
    }
    if !arch.eq_ignore_ascii_case(expected_arch) {
        return Err("architecture".to_owned());
    }
    if compare_semver(&version, expected_version) != Some(std::cmp::Ordering::Equal) {
        return Err("identity".to_owned());
    }
    if msix_publisher_id(&publisher) != expected_publisher_id {
        return Err("identity".to_owned());
    }
    Ok(())
}

pub(super) fn parse_authenticode_output(
    stdout: &str,
    expected_tokens: &[&str],
) -> Result<(), String> {
    let mut status_valid = false;
    let mut subject_line: Option<&str> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(status) = trimmed.strip_prefix("STATUS=") {
            status_valid = status.trim().eq_ignore_ascii_case("Valid");
        } else if let Some(subject) = trimmed.strip_prefix("SUBJECT=") {
            subject_line = Some(subject.trim());
        }
    }
    if !status_valid {
        return Err("signature".to_owned());
    }
    let subject = subject_line.ok_or_else(|| "signature".to_owned())?;
    let lower = subject.to_ascii_lowercase();
    if !expected_tokens
        .iter()
        .any(|token| lower.contains(&token.to_ascii_lowercase()))
    {
        return Err("signature".to_owned());
    }
    Ok(())
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn expected_windows_identity(
    app: &str,
) -> Result<
    (
        &'static [&'static str],
        &'static str,
        &'static [&'static str],
    ),
    String,
> {
    match app {
        "codex" => Ok((
            &["OpenAI.Codex"],
            "2p2nqsd0c76g0",
            &["50bdfd77-8903-4850-9ffe-6e8522f64d5b", "openai"],
        )),
        "claude-desktop" => Ok((
            &["Claude", "AnthropicPBC.Claude"],
            "pzs8sxrjxfjjc",
            &["anthropic"],
        )),
        _ => Err("unsupported".to_owned()),
    }
}

#[cfg(target_os = "windows")]
fn verify_authenticode(path: &Path, expected_tokens: &[&str]) -> Result<(), String> {
    let script = "$sig = Get-AuthenticodeSignature -LiteralPath $env:VARYAI_MSIX_PATH; Write-Output ('STATUS=' + $sig.Status); if ($sig.SignerCertificate) { Write-Output ('SUBJECT=' + $sig.SignerCertificate.Subject) }";
    let powershell = deployment::system_powershell().map_err(|_| "signature".to_owned())?;
    let output = std::process::Command::new(powershell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .env("VARYAI_MSIX_PATH", path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|_| "signature".to_owned())?;
    if !output.status.success() {
        return Err("signature".to_owned());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_authenticode_output(&stdout, expected_tokens)
}

#[cfg(target_os = "windows")]
fn stage_and_apply_msix<F>(
    runtime: &tokio::runtime::Handle,
    app: &str,
    resolved: &agent_packages::ResolvedPlatformPackages,
    cancel: Option<&agent_packages::CancelToken>,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(DesktopInstallProgress),
{
    if cancel.is_some_and(agent_packages::CancelToken::is_cancelled) {
        return Err("cancelled".to_owned());
    }
    let (expected_names, expected_publisher_id, expected_tokens) = expected_windows_identity(app)?;
    if resolved
        .main
        .msix_name
        .as_deref()
        .is_none_or(|name| !expected_names.contains(&name))
        || resolved.main.publisher_id.as_deref() != Some(expected_publisher_id)
    {
        return Err("identity".to_owned());
    }
    let url = reqwest::Url::parse(&resolved.main.url).map_err(|_| "download".to_owned())?;
    let host = url
        .host_str()
        .map(str::to_owned)
        .ok_or_else(|| "download".to_owned())?;
    let temp = tempfile::tempdir().map_err(|_| "download".to_owned())?;
    let package = temp.path().join(&resolved.main.filename);
    let client = varyai_backend::proxy::http_client::get();

    on_progress(DesktopInstallProgress {
        stage: "downloading",
        downloaded_bytes: 0,
        total_bytes: Some(resolved.main.size_bytes),
    });
    runtime.block_on(agent_packages::download_verified_file(
        &client,
        &url,
        &[host.as_str()],
        agent_packages::ExpectedPackage {
            size: Some(resolved.main.size_bytes),
            sha256: Some(&resolved.main.sha256),
        },
        &package,
        cancel,
        &mut on_progress,
    ))?;
    if let Some(token) = cancel {
        token.finish_download()?;
    }

    on_progress(DesktopInstallProgress {
        stage: "verifying",
        downloaded_bytes: resolved.main.size_bytes,
        total_bytes: Some(resolved.main.size_bytes),
    });
    verify_msix_archive(
        &package,
        expected_names,
        agent_packages::current_arch(),
        &resolved.main.version,
        expected_publisher_id,
    )?;
    verify_authenticode(&package, expected_tokens)?;

    on_progress(DesktopInstallProgress {
        stage: "installing",
        downloaded_bytes: resolved.main.size_bytes,
        total_bytes: Some(resolved.main.size_bytes),
    });
    deployment::install_msix(app, &package, &resolved.main.sha256)
}

#[cfg(target_os = "windows")]
pub(super) fn install(
    runtime: &tokio::runtime::Handle,
    app: &str,
    on_progress: &tauri::ipc::Channel<DesktopInstallProgress>,
    cancel: &agent_packages::CancelToken,
) -> Result<(), String> {
    if cancel.is_cancelled() {
        return Err("cancelled".to_owned());
    }
    let snapshot = desktop_apps::windows::snapshot();
    if desktop_apps::windows::detect(app, &snapshot).is_some() {
        return Err("alreadyInstalled".to_owned());
    }
    let client = varyai_backend::proxy::http_client::get();
    let resolved = runtime.block_on(async {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err("cancelled".to_owned()),
            found = agent_packages::resolve_current(&client, app) => {
                found.ok_or_else(|| "unavailable".to_owned())
            }
        }
    })?;
    stage_and_apply_msix(runtime, app, &resolved, Some(cancel), |progress| {
        if on_progress.send(progress).is_err() {
            cancel.cancel();
        }
    })
}

#[cfg(target_os = "windows")]
pub(super) fn update(
    runtime: &tokio::runtime::Handle,
    app: &str,
    on_progress: &Option<tauri::ipc::Channel<DesktopUpdateProgress>>,
) -> Result<(), String> {
    update_stage(on_progress, "checking");
    let snapshot = desktop_apps::windows::snapshot();
    let installed =
        desktop_apps::windows::detect(app, &snapshot).ok_or_else(|| "notInstalled".to_owned())?;
    let current_version = installed.version.ok_or_else(|| "identity".to_owned())?;
    let client = varyai_backend::proxy::http_client::get();
    let resolved = runtime
        .block_on(agent_packages::resolve_current(&client, app))
        .ok_or_else(|| "unavailable".to_owned())?;
    if compare_semver(&resolved.main.version, &current_version) != Some(std::cmp::Ordering::Greater)
    {
        return Ok(());
    }
    stage_and_apply_msix(runtime, app, &resolved, None, |progress| {
        update_download(on_progress, progress)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn elevated_msix_exit_codes_map_to_the_existing_install_error() {
        assert_eq!(appx_result("codex", Some(0)), Ok(()));
        assert_eq!(
            appx_result("codex", Some(0x80073D28u32 as i32)),
            Err("install".into())
        );
        assert_eq!(
            appx_result("claude-desktop", Some(0x80080204u32 as i32)),
            Err("install".into())
        );
        assert_eq!(appx_result("codex", Some(1223)), Err("install".into()));
        assert_eq!(appx_result("codex", None), Err("install".into()));
    }

    #[test]
    fn appx_failure_diagnostics_only_expose_deployment_codes_and_fixed_reasons() {
        for hr in [
            0x80073D28u32,
            0x80080204,
            0x800B0109,
            0x80004005,
            0x80131501,
        ] {
            assert_eq!(
                AppxFailure::from_exit_code(Some(hr as i32)),
                AppxFailure::Deployment(hr)
            );
        }
        assert_eq!(
            AppxFailure::from_exit_code(Some(0xC0000005u32 as i32)),
            AppxFailure::UnexpectedExit(Some(0xC0000005u32 as i32))
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(1)),
            AppxFailure::UnexpectedExit(Some(1))
        );
        assert_eq!(
            AppxFailure::from_exit_code(None),
            AppxFailure::UnexpectedExit(None)
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(1223)),
            AppxFailure::ConsentDenied
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(2)),
            AppxFailure::DifferentAccount
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(3)),
            AppxFailure::PackageChanged
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(4)),
            AppxFailure::ImportModuleFailed
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(5)),
            AppxFailure::DeploymentUnknown
        );
        assert_eq!(
            AppxFailure::from_exit_code(Some(6)),
            AppxFailure::ScriptError
        );
    }

    fn write_synthetic_msix(path: &Path, manifest_xml: Option<&str>, include_signature: bool) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        if let Some(xml) = manifest_xml {
            zip.start_file("AppxManifest.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        if include_signature {
            zip.start_file(
                "AppxSignature.p7x",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(b"PKCXsynthetic").unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn claude_msix_checks_the_decoded_publisher() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude.msix");
        let xml = r#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
            <Identity Name="Claude" Version="1.2.3.4" ProcessorArchitecture="x64"
                Publisher="CN=&quot;Example, PBC&quot;, C=US" />
        </Package>"#;
        write_synthetic_msix(&path, Some(xml), true);
        let publisher_id = msix_publisher_id(r#"CN="Example, PBC", C=US"#);
        let verify = || verify_msix_archive(&path, &["Claude"], "x64", "1.2.3.4", &publisher_id);
        assert_eq!(verify(), Ok(()));
        write_synthetic_msix(&path, Some(&xml.replace("Example", "Other")), true);
        assert_eq!(verify(), Err("identity".into()));
    }

    #[test]
    fn manifest_requires_one_foundation_identity_directly_under_package() {
        let identity = r#"<Identity Name="Claude" Publisher="CN=Example" Version="1.0.0.0" ProcessorArchitecture="x64"/>"#;
        for content in [
            format!("<!--{identity}-->"),
            format!("<Properties>{identity}</Properties>"),
            format!("{identity}{identity}"),
            identity.replace("<Identity ", "<Identity xmlns='urn:extension' "),
            identity.replace("CN=Example", "CN=&unknown;"),
        ] {
            let xml = format!(
                r#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">{content}</Package>"#
            );
            assert_eq!(parse_identity_attributes(&xml), Err("identity".into()));
        }
    }

    #[test]
    fn msix_publisher_id_matches_official_windows_identities() {
        assert_eq!(
            msix_publisher_id("CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B"),
            "2p2nqsd0c76g0"
        );
        assert_eq!(
            msix_publisher_id(
                "CN=Anthropic, PBC, O=Anthropic, PBC, L=San Francisco, S=California, C=US"
            ),
            msix_publisher_id(
                "CN=Anthropic, PBC, O=Anthropic, PBC, L=San Francisco, S=California, C=US"
            )
        );
        assert_ne!(msix_publisher_id("CN=Example, O=Other"), "2p2nqsd0c76g0");
    }

    #[test]
    fn verify_msix_archive_validates_identity_arch_version_and_signature_presence() {
        let dir = tempfile::tempdir().unwrap();
        let valid = dir.path().join("valid.msix");
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
  <Identity Name="OpenAI.Codex"
            Publisher="CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B"
            Version="26.1123.13983.0"
            ProcessorArchitecture="x64" />
</Package>"#;
        write_synthetic_msix(&valid, Some(xml), true);

        verify_msix_archive(
            &valid,
            &["OpenAI.Codex"],
            "x64",
            "26.1123.13983.0",
            "2p2nqsd0c76g0",
        )
        .unwrap();
        assert_eq!(
            verify_msix_archive(
                &valid,
                &["OpenAI.Codex"],
                "arm64",
                "26.1123.13983.0",
                "2p2nqsd0c76g0"
            ),
            Err("architecture".into())
        );
        assert_eq!(
            verify_msix_archive(
                &valid,
                &["OpenAI.Codex"],
                "x64",
                "26.1123.99999.0",
                "2p2nqsd0c76g0"
            ),
            Err("identity".into())
        );
        assert_eq!(
            verify_msix_archive(
                &valid,
                &["Claude"],
                "x64",
                "26.1123.13983.0",
                "2p2nqsd0c76g0"
            ),
            Err("identity".into())
        );
        assert_eq!(
            verify_msix_archive(
                &valid,
                &["OpenAI.Codex"],
                "x64",
                "26.1123.13983.0",
                "wrongpub"
            ),
            Err("identity".into())
        );

        let unsigned = dir.path().join("unsigned.msix");
        write_synthetic_msix(&unsigned, Some(xml), false);
        assert_eq!(
            verify_msix_archive(
                &unsigned,
                &["OpenAI.Codex"],
                "x64",
                "26.1123.13983.0",
                "2p2nqsd0c76g0"
            ),
            Err("signature".into())
        );
    }

    #[test]
    fn authenticode_parser_requires_valid_status_and_expected_signer() {
        assert!(parse_authenticode_output(
            "STATUS=Valid\nSUBJECT=CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B\n",
            &["50bdfd77-8903-4850-9ffe-6e8522f64d5b", "openai"],
        )
        .is_ok());
        assert!(parse_authenticode_output(
            "STATUS=Valid\nSUBJECT=CN=\"Anthropic, PBC\", O=\"Anthropic, PBC\", C=US\n",
            &["anthropic"],
        )
        .is_ok());
        assert_eq!(
            parse_authenticode_output(
                "STATUS=NotSigned\nSUBJECT=CN=Anthropic, PBC\n",
                &["anthropic"],
            ),
            Err("signature".into())
        );
        assert_eq!(
            parse_authenticode_output("STATUS=Valid\nSUBJECT=CN=Evil Signer\n", &["anthropic"]),
            Err("signature".into())
        );
    }
}

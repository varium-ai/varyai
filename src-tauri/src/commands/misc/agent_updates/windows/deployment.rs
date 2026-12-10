use super::AppxFailure;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::path::Path;

#[cfg(target_os = "windows")]
use super::{appx_result, CREATE_NO_WINDOW};
#[cfg(target_os = "windows")]
use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
        WAIT_OBJECT_0,
    },
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
    },
    UI::{
        Shell::{
            ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
            SHELLEXECUTEINFOW,
        },
        WindowsAndMessaging::SW_HIDE,
    },
};

const POWERSHELL_OPTIONS: &[&str] = &[
    "-NoLogo",
    "-NoProfile",
    "-NonInteractive",
    "-ExecutionPolicy",
    "Bypass",
];

fn is_valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_windows_sid(raw: &str) -> Option<&str> {
    let sid = raw.trim().trim_start_matches('\u{feff}').trim();
    sid.strip_prefix("S-1-")
        .filter(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'-')
        })
        .map(|_| sid)
}

fn compact_powershell_script(source: &str) -> String {
    let source = source.trim_start_matches('\u{feff}');
    let mut compacted = String::with_capacity(source.len());
    let mut prev_ended_block_open = false;

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !compacted.is_empty() {
            let no_semicolon = prev_ended_block_open
                || line.starts_with('}')
                || line.starts_with("catch")
                || line.starts_with("finally")
                || line.starts_with("else");
            compacted.push_str(if no_semicolon { " " } else { "; " });
        }
        compacted.push_str(line);
        prev_ended_block_open = line.ends_with('{');
    }

    compacted
}

fn encode_package_assignment(path: &Path) -> Result<String, AppxFailure> {
    if let Some(utf8) = path.to_str() {
        let encoded = STANDARD.encode(utf8.as_bytes());
        return Ok(format!(
            "$p=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{encoded}'))"
        ));
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        let utf16le: Vec<u8> = path
            .as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect();
        let encoded = STANDARD.encode(utf16le);
        Ok(format!(
            "$p=[Text.Encoding]::Unicode.GetString([Convert]::FromBase64String('{encoded}'))"
        ))
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err(AppxFailure::InvalidInput)
    }
}

fn build_elevated_command(path: &Path, sha256: &str, sid: &str) -> Result<String, AppxFailure> {
    if !is_valid_sha256(sha256) || parse_windows_sid(sid).is_none() {
        return Err(AppxFailure::InvalidInput);
    }
    let path_assign = encode_package_assignment(path)?;
    let body = compact_powershell_script(include_str!("install-msix.ps1"));
    let script = format!("{path_assign};$h='{sha256}';$s='{sid}';{body}");
    if script.contains(['"', '\r', '\n', '\0']) || script.ends_with('\\') {
        return Err(AppxFailure::InvalidInput);
    }
    Ok(script)
}

fn build_elevated_parameters(path: &Path, sha256: &str, sid: &str) -> Result<String, AppxFailure> {
    let command = build_elevated_command(path, sha256, sid)?;
    Ok(format!(
        "{} -Command \"{command}\"",
        POWERSHELL_OPTIONS.join(" ")
    ))
}

#[cfg(target_os = "windows")]
pub(super) fn system_powershell() -> Result<PathBuf, AppxFailure> {
    let mut buffer = [0u16; 260];
    // Windows supplies the system directory independently of PATH and SystemRoot.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(AppxFailure::PowerShellLookup);
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe"))
}

#[cfg(target_os = "windows")]
fn invoking_user_sid(powershell: &Path) -> Result<String, AppxFailure> {
    let output = Command::new(powershell)
        .args(POWERSHELL_OPTIONS)
        .args([
            "-Command",
            "[Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stderr(Stdio::null())
        .output()
        .map_err(|_| AppxFailure::SidLookup(None))?;
    if !output.status.success() {
        return Err(AppxFailure::SidLookup(output.status.code()));
    }
    let stdout =
        std::str::from_utf8(&output.stdout).map_err(|_| AppxFailure::SidLookup(Some(0)))?;
    let sid = parse_windows_sid(stdout).ok_or(AppxFailure::SidLookup(Some(0)))?;
    Ok(sid.to_owned())
}

#[cfg(target_os = "windows")]
struct ComGuard(bool);

#[cfg(target_os = "windows")]
impl ComGuard {
    fn init_sta() -> Result<Self, AppxFailure> {
        let hr = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(AppxFailure::ComInit(hr))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(target_os = "windows")]
struct ProcessHandle(HANDLE);

#[cfg(target_os = "windows")]
impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // This process handle is owned by the caller of ShellExecuteExW.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(target_os = "windows")]
fn run_elevated_on_sta_thread(powershell: &Path, parameters: &str) -> Result<i32, AppxFailure> {
    use std::os::windows::ffi::OsStrExt;

    let _com = ComGuard::init_sta()?;
    let verb: Vec<_> = "runas".encode_utf16().chain([0]).collect();
    let executable: Vec<_> = powershell.as_os_str().encode_wide().chain([0]).collect();
    let arguments: Vec<_> = parameters.encode_utf16().chain([0]).collect();
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: executable.as_ptr(),
        lpParameters: arguments.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // The argument buffers live through ShellExecuteExW. Wait before the staging directory is dropped.
    if unsafe { ShellExecuteExW(&mut launch) } == 0 {
        let win32_error = unsafe { GetLastError() };
        let hinst = launch.hInstApp as usize;
        return Err(if win32_error == ERROR_CANCELLED {
            AppxFailure::ConsentDenied
        } else {
            AppxFailure::ShellExecute { win32_error, hinst }
        });
    }
    if launch.hProcess.is_null() {
        return Err(AppxFailure::MissingProcessHandle);
    }
    let process = ProcessHandle(launch.hProcess);
    let wait_result = unsafe { WaitForSingleObject(process.0, INFINITE) };
    if wait_result != WAIT_OBJECT_0 {
        return Err(AppxFailure::ProcessWait {
            wait_result,
            win32_error: unsafe { GetLastError() },
        });
    }
    let mut exit_code = 0;
    if unsafe { GetExitCodeProcess(process.0, &mut exit_code) } == 0 {
        return Err(AppxFailure::ProcessWait {
            wait_result,
            win32_error: unsafe { GetLastError() },
        });
    }
    Ok(exit_code as i32)
}

#[cfg(target_os = "windows")]
fn run_elevated(powershell: PathBuf, parameters: String) -> Result<i32, AppxFailure> {
    // Dedicated OS thread guarantees clean STA COM initialization away from Tokio's blocking pool.
    std::thread::spawn(move || run_elevated_on_sta_thread(&powershell, &parameters))
        .join()
        .map_err(|_| AppxFailure::UnexpectedExit(None))?
}

#[cfg(target_os = "windows")]
pub(super) fn install_msix(app: &str, path: &Path, sha256: &str) -> Result<(), String> {
    let powershell = system_powershell().map_err(|failure| {
        failure.log(app);
        "install".to_owned()
    })?;
    let sid = invoking_user_sid(&powershell).map_err(|failure| {
        failure.log(app);
        "install".to_owned()
    })?;
    let parameters = build_elevated_parameters(path, sha256, &sid).map_err(|failure| {
        failure.log(app);
        "install".to_owned()
    })?;
    let code = run_elevated(powershell, parameters).map_err(|failure| {
        failure.log(app);
        "install".to_owned()
    })?;
    appx_result(app, Some(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL_EXECUTE_SAFE_PARAM_LIMIT: usize = 2048;

    #[test]
    fn elevated_parameters_stay_compact_and_safe_for_shellexecute() {
        let sha = "0123456789abcdef".repeat(4);
        let sid = "S-1-5-21-1234567890-1234567890-1234567890-1001";

        let typical =
            Path::new(r"C:\Users\Administrator\AppData\Local\Temp\.tmpAbCdEf\OpenAI.Codex.msix");
        let unicode =
            Path::new(r"C:\Users\测试's user\AppData\Local\Temp\.tmpAbCdEf\Claude-Setup-x64.msix");
        let long_dir = "a".repeat(203);
        let max_path_str =
            format!(r"C:\Users\{long_dir}\AppData\Local\Temp\.tmp123456\OpenAI.Codex.msix");
        assert_eq!(max_path_str.len(), 260);
        let max_path = Path::new(&max_path_str);

        for path in [typical, unicode, max_path] {
            let params = build_elevated_parameters(path, &sha, sid).unwrap();
            let utf16_len = params.encode_utf16().count();
            assert!(
                utf16_len < SHELL_EXECUTE_SAFE_PARAM_LIMIT,
                "lpParameters too long for ShellExecuteExW: {utf16_len} >= {SHELL_EXECUTE_SAFE_PARAM_LIMIT}"
            );
            assert!(params.is_ascii());
            assert!(params.contains(" -Command \""));
            assert!(!params.contains("-EncodedCommand"));

            let command = build_elevated_command(path, &sha, sid).unwrap();
            assert!(!command.contains(['"', '\r', '\n', '\0', '#']));
            assert!(!command.ends_with('\\'));
            assert_eq!(
                compact_powershell_script("\u{feff}# leading comment\n$a = 1\n"),
                "$a = 1"
            );
            for expected_fragment in [
                "exit 2",
                "exit 3",
                "exit 4",
                "exit 5",
                "exit 6",
                "Import-Module",
                "Add-AppxPackage",
                "0x(8[0-9a-f]{7})",
                "0x80130000",
            ] {
                assert!(
                    command.contains(expected_fragment),
                    "missing fragment {expected_fragment:?} in compacted command"
                );
            }
        }
    }

    #[test]
    fn elevated_parameters_reject_malformed_sha256_or_sid() {
        let path = Path::new(r"C:\Temp\pkg.msix");
        let valid_sha = "a".repeat(64);
        let valid_sid = "S-1-5-21-100-200-300-1001";

        for bad_sha in [
            "",
            "abc",
            &"g".repeat(64),
            &format!("{}'; calc.exe; '", "a".repeat(48)),
        ] {
            assert_eq!(
                build_elevated_parameters(path, bad_sha, valid_sid),
                Err(AppxFailure::InvalidInput)
            );
        }

        for bad_sid in ["", "S-1-", "S-2-5-21-100", "S-1-5-21'; calc.exe; '"] {
            assert_eq!(
                build_elevated_parameters(path, &valid_sha, bad_sid),
                Err(AppxFailure::InvalidInput)
            );
        }
    }

    #[test]
    fn elevated_command_limits_autoload_to_system_modules_before_importing_appx() {
        let command = build_elevated_command(
            Path::new(r"C:\Temp\pkg.msix"),
            &"a".repeat(64),
            "S-1-5-21-100-200-300-1001",
        )
        .unwrap();
        let restrict_path = command
            .find(r"$env:PSModulePath = $PSHOME + '\Modules'")
            .expect("restrict module discovery to the system directory");
        let enable_autoload = command
            .find("$PSModuleAutoLoadingPreference = 'All'")
            .expect("allow Appx to auto-load its system dependencies");
        let import_appx = command
            .find(r"Microsoft.PowerShell.Core\Import-Module ($PSHOME + '\Modules\Appx\Appx.psd1')")
            .expect("import Appx by its absolute system path");
        assert!(restrict_path < enable_autoload && enable_autoload < import_appx);
    }

    #[test]
    fn windows_sid_parser_trims_bom_and_whitespace() {
        assert_eq!(
            parse_windows_sid("\u{feff} S-1-5-21-123-456-789-1001 \r\n"),
            Some("S-1-5-21-123-456-789-1001")
        );
        assert_eq!(parse_windows_sid("S-1-"), None);
        assert_eq!(parse_windows_sid("not-a-sid"), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn powershell_validates_account_hash_and_surfaces_appx_hresult() {
        use sha2::{Digest, Sha256};

        let powershell = system_powershell().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("test's 安装 package.msix");
        let payload = b"synthetic package";
        std::fs::write(&package, payload).unwrap();
        let real_sha256: String = Sha256::digest(payload)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let sid = invoking_user_sid(&powershell).unwrap();

        for (account, hash, expected) in [
            ("S-1-0-0", "0".repeat(64), Some(2)),
            (sid.as_str(), "0".repeat(64), Some(3)),
        ] {
            let params = build_elevated_parameters(&package, &hash, account).unwrap();
            let status = Command::new(&powershell)
                .raw_arg(&params)
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            assert_eq!(status.code(), expected);
        }

        let params = build_elevated_parameters(&package, &real_sha256, &sid).unwrap();
        let status = Command::new(&powershell)
            .raw_arg(&params)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        let failure = AppxFailure::from_exit_code(status.code());
        if failure == AppxFailure::ImportModuleFailed {
            // Appx can be unavailable on Windows Server CI. A workstation must reach deployment.
            let server = Command::new(&powershell)
                .args(POWERSHELL_OPTIONS)
                .args([
                    "-Command",
                    r"if ((Get-ItemPropertyValue 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' InstallationType) -like 'Server*') { exit 0 } else { exit 1 }",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            if server.success() {
                eprintln!("Appx deployment assertion skipped because the module failed to load on Windows Server");
                return;
            }
        }
        assert!(
            matches!(failure, AppxFailure::Deployment(code) if code != 0x8007_0020),
            "expected non-sharing-violation Appx deployment HRESULT, got {failure:?} (raw={:?})",
            status.code()
        );
    }
}

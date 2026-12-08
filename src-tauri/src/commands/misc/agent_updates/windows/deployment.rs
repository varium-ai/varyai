use super::{appx_result, AppxFailure, CREATE_NO_WINDOW};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0},
    System::{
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

pub(super) fn system_powershell() -> Result<PathBuf, AppxFailure> {
    let mut buffer = [0u16; 260];
    // Windows supplies the system directory independently of PATH and SystemRoot.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(AppxFailure::Other);
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe"))
}

fn encode_utf16(value: impl IntoIterator<Item = u16>) -> String {
    STANDARD.encode(
        value
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

fn command_payload(path: &Path, sha256: &str, sid: &str) -> String {
    use std::os::windows::ffi::OsStrExt;

    let path = encode_utf16(path.as_os_str().encode_wide());
    // Encode all argument data before embedding it in PowerShell source.
    let sha256 = STANDARD.encode(sha256);
    let sid = STANDARD.encode(sid);
    let script = format!(
        "$package = [Text.Encoding]::Unicode.GetString([Convert]::FromBase64String('{path}'))\n\
         $sha256 = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String('{sha256}'))\n\
         $sid = [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String('{sid}'))\n{}",
        include_str!("install-msix.ps1")
    );
    encode_utf16(script.encode_utf16())
}

fn invoking_user_sid(powershell: &Path) -> Result<String, AppxFailure> {
    let output = Command::new(powershell)
        .args(POWERSHELL_OPTIONS)
        .args([
            "-Command",
            "[System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stderr(Stdio::null())
        .output()
        .map_err(|_| AppxFailure::Other)?;
    let sid = std::str::from_utf8(&output.stdout)
        .map_err(|_| AppxFailure::Other)?
        .trim();
    if !output.status.success()
        || !sid.strip_prefix("S-1-").is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'-')
        })
    {
        return Err(AppxFailure::Other);
    }
    Ok(sid.to_owned())
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // This process handle is owned by the caller of ShellExecuteExW.
        unsafe { CloseHandle(self.0) };
    }
}

fn run_elevated(powershell: &Path, payload: &str) -> Result<i32, AppxFailure> {
    use std::os::windows::ffi::OsStrExt;

    let verb: Vec<_> = "runas".encode_utf16().chain([0]).collect();
    let executable: Vec<_> = powershell.as_os_str().encode_wide().chain([0]).collect();
    let arguments: Vec<_> = format!("{} -EncodedCommand {payload}", POWERSHELL_OPTIONS.join(" "))
        .encode_utf16()
        .chain([0])
        .collect();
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
        return Err(if unsafe { GetLastError() } == ERROR_CANCELLED {
            AppxFailure::ConsentDenied
        } else {
            AppxFailure::Other
        });
    }
    if launch.hProcess.is_null() {
        return Err(AppxFailure::Other);
    }
    let process = ProcessHandle(launch.hProcess);
    let mut exit_code = 0;
    if unsafe { WaitForSingleObject(process.0, INFINITE) } != WAIT_OBJECT_0
        || unsafe { GetExitCodeProcess(process.0, &mut exit_code) } == 0
    {
        return Err(AppxFailure::Other);
    }
    Ok(exit_code as i32)
}

pub(super) fn install_msix(path: &Path, sha256: &str) -> Result<(), String> {
    let powershell = system_powershell().map_err(|failure| {
        failure.log();
        "install".to_owned()
    })?;
    let sid = invoking_user_sid(&powershell).map_err(|failure| {
        failure.log();
        "install".to_owned()
    })?;
    let code =
        run_elevated(&powershell, &command_payload(path, sha256, &sid)).map_err(|failure| {
            failure.log();
            "install".to_owned()
        })?;
    appx_result(Some(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_refuses_another_account_or_changed_package_before_deployment() {
        let powershell = system_powershell().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("test's 安装 package.msix");
        std::fs::write(&package, b"synthetic package").unwrap();
        let sid = invoking_user_sid(&powershell).unwrap();

        for (account, expected) in [("S-1-0-0", 2), (sid.as_str(), 3)] {
            let status = Command::new(&powershell)
                .args(POWERSHELL_OPTIONS)
                .args([
                    "-EncodedCommand",
                    &command_payload(&package, &"0".repeat(64), account),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(expected));
        }
    }
}

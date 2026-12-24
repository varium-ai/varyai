//! Native Windows lifecycle operations retain process handles across identity checks.
use super::super::FAILED;
use super::*;
use std::{
    mem, ptr,
    time::{Duration, Instant},
};
use windows_sys::{
    Wdk::System::Threading::{
        NtQueryInformationProcess, ProcessCommandLineInformation, ProcessImageFileNameWin32,
    },
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER,
            ERROR_INVALID_WINDOW_HANDLE, ERROR_NO_MORE_FILES, FILETIME, HANDLE, HWND,
            INVALID_HANDLE_VALUE, LPARAM, UNICODE_STRING,
        },
        Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER},
        Storage::Packaging::Appx::{GetApplicationUserModelId, GetPackagesByPackageFamily},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes,
                OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, TerminateProcess,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
            },
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
                SW_SHOWNORMAL, WM_CLOSE,
            },
        },
    },
};

pub(super) struct Native<'a> {
    app: &'a str,
    codex_store_only: bool,
    verbose: bool,
}
impl<'a> Native<'a> {
    pub(super) fn new(app: &'a str) -> Self {
        Self {
            app,
            codex_store_only: false,
            verbose: false,
        }
    }

    pub(super) fn for_restart(app: &'a str) -> Self {
        Self {
            app,
            codex_store_only: false,
            verbose: true,
        }
    }

    pub(super) fn codex_recovery() -> Self {
        Self {
            app: "codex",
            codex_store_only: true,
            verbose: true,
        }
    }

    fn verbose_app(&self) -> Option<&str> {
        self.verbose.then_some(self.app)
    }
}
fn log_probe_error(verbose_app: Option<&str>, api: &str, code: u32) {
    if let Some(app) = verbose_app {
        log::warn!("[DesktopRestart] windows probe_failed app={app} api={api} code={code}");
    }
}
struct Handle(HANDLE);
impl Handle {
    fn new(handle: HANDLE) -> Result<Self, String> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            Err(FAILED.into())
        } else {
            Ok(Self(handle))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn process_exited(handle: HANDLE) -> bool {
    let mut code = 0;
    unsafe { GetExitCodeProcess(handle, &mut code) != 0 && code != 259 }
}
fn open_live(pid: u32, access: u32, verbose_app: Option<&str>) -> Result<Option<Handle>, String> {
    let handle = unsafe { OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        let error = unsafe { GetLastError() };
        if error == ERROR_INVALID_PARAMETER {
            Ok(None)
        } else {
            log_probe_error(verbose_app, "OpenProcess", error);
            Err(FAILED.into())
        }
    } else {
        Ok(Some(Handle(handle)))
    }
}
fn utf16(value: &[u16]) -> Result<String, String> {
    String::from_utf16(
        &value[..value
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(value.len())],
    )
    .map_err(|_| FAILED.into())
}
fn user(process: HANDLE, verbose_app: Option<&str>) -> Result<Vec<usize>, String> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        log_probe_error(verbose_app, "OpenProcessToken", unsafe { GetLastError() });
        return Err(FAILED.into());
    }
    let token = Handle::new(token)?;
    let mut size = 0;
    unsafe {
        GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut size);
    }
    if size < mem::size_of::<TOKEN_USER>() as u32 || size > 65536 {
        if let Some(app) = verbose_app {
            log::warn!(
                "[DesktopRestart] windows probe_failed app={app} api=GetTokenInformation_size size={size}"
            );
        }
        return Err(FAILED.into());
    }
    let mut buffer = vec![0usize; (size as usize).div_ceil(mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        log_probe_error(verbose_app, "GetTokenInformation", unsafe {
            GetLastError()
        });
        return Err(FAILED.into());
    }
    Ok(buffer)
}
fn owned(process: HANDLE, pid: u32, verbose_app: Option<&str>) -> Result<bool, String> {
    let own = user(unsafe { GetCurrentProcess() }, verbose_app)?;
    let other = user(process, verbose_app)?;
    let own = unsafe { &*own.as_ptr().cast::<TOKEN_USER>() };
    let other = unsafe { &*other.as_ptr().cast::<TOKEN_USER>() };
    let mut own_session = 0;
    let mut other_session = 0;
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session) } == 0 {
        log_probe_error(verbose_app, "ProcessIdToSessionId_self", unsafe {
            GetLastError()
        });
        return Err(FAILED.into());
    }
    if unsafe { ProcessIdToSessionId(pid, &mut other_session) } == 0 {
        log_probe_error(verbose_app, "ProcessIdToSessionId_target", unsafe {
            GetLastError()
        });
        return Err(FAILED.into());
    }
    Ok(own_session == other_session && unsafe { EqualSid(own.User.Sid, other.User.Sid) } != 0)
}

fn native_image_path(handle: HANDLE, verbose_app: Option<&str>) -> Result<String, String> {
    let mut required = 0;
    let status = unsafe {
        NtQueryInformationProcess(
            handle,
            ProcessImageFileNameWin32,
            ptr::null_mut(),
            0,
            &mut required,
        )
    };
    let header = mem::size_of::<UNICODE_STRING>();
    if required < header as u32 || required > 128 * 1024 {
        if let Some(app) = verbose_app {
            log::warn!("[DesktopRestart] windows probe_failed app={app} api=ProcessImageFileNameWin32_size ntstatus=0x{:08x} size={required}", status as u32);
        }
        return Err(FAILED.into());
    }
    let mut buffer = vec![0usize; (required as usize).div_ceil(mem::size_of::<usize>())];
    let capacity = buffer.len() * mem::size_of::<usize>();
    let mut returned = 0;
    let status = unsafe {
        NtQueryInformationProcess(
            handle,
            ProcessImageFileNameWin32,
            buffer.as_mut_ptr().cast(),
            capacity as u32,
            &mut returned,
        )
    };
    if status < 0 {
        if let Some(app) = verbose_app {
            log::warn!("[DesktopRestart] windows probe_failed app={app} api=ProcessImageFileNameWin32 ntstatus=0x{:08x}", status as u32);
        }
        return Err(FAILED.into());
    }
    let value = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    let range = image_string_range(
        buffer.as_ptr() as usize,
        capacity,
        returned as usize,
        header,
        value.Buffer as usize,
        value.Length as usize,
        value.MaximumLength as usize,
    )
    .ok_or(FAILED)?;
    let units = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>().add(range.start).cast::<u16>(),
            range.len() / 2,
        )
    };
    String::from_utf16(units).map_err(|_| FAILED.into())
}

fn image_path(handle: HANDLE, verbose_app: Option<&str>) -> Result<String, String> {
    query_image_with(
        || {
            let mut buffer = vec![0u16; 32768];
            let mut size = buffer.len() as u32;
            if unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) } == 0
            {
                log_probe_error(verbose_app, "QueryFullProcessImageNameW", unsafe {
                    GetLastError()
                });
                return Err(FAILED.into());
            }
            let units = buffer.get(..size as usize).ok_or(FAILED)?;
            utf16(units)
        },
        || {
            let result = native_image_path(handle, verbose_app);
            if result.is_ok() {
                if let Some(app) = verbose_app {
                    log::info!("[DesktopRestart] windows image_probe_recovered app={app} api=ProcessImageFileNameWin32");
                }
            }
            result
        },
    )
}
fn identity(
    handle: HANDLE,
    pid: u32,
    parent: u32,
    verbose_app: Option<&str>,
) -> Result<Process, String> {
    let mut code = 0;
    if unsafe { GetExitCodeProcess(handle, &mut code) } == 0 {
        log_probe_error(verbose_app, "GetExitCodeProcess", unsafe { GetLastError() });
        return Err(CHANGED.into());
    }
    if code != 259 {
        if let Some(app) = verbose_app {
            log::warn!(
                "[DesktopRestart] windows probe_failed app={app} api=GetExitCodeProcess_exited exit_code={code}"
            );
        }
        return Err(CHANGED.into());
    }
    if !owned(handle, pid, verbose_app)? {
        return Err(FAILED.into());
    }
    let image = image_path(handle, verbose_app)?;
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        log_probe_error(verbose_app, "GetProcessTimes", unsafe { GetLastError() });
        return Err(FAILED.into());
    }
    let created = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    let mut id = vec![0u16; 512];
    let mut size = id.len() as u32;
    let aumid = if unsafe { GetApplicationUserModelId(handle, &mut size, id.as_mut_ptr()) } == 0 {
        Some(utf16(&id)?)
    } else {
        None
    };
    Ok(Process {
        pid,
        parent,
        image,
        args: vec![],
        created,
        aumid,
    })
}
fn command_line(handle: HANDLE, verbose_app: Option<&str>) -> Result<Vec<String>, String> {
    let mut size = 0;
    let query_size_status = unsafe {
        NtQueryInformationProcess(
            handle,
            ProcessCommandLineInformation,
            ptr::null_mut(),
            0,
            &mut size,
        )
    };
    if size < mem::size_of::<UNICODE_STRING>() as u32 || size > 256 * 1024 {
        if let Some(app) = verbose_app {
            log::warn!(
                "[DesktopRestart] windows probe_failed app={app} api=NtQueryInformationProcess_size ntstatus=0x{:08x} size={size}",
                query_size_status as u32
            );
        }
        return Err(FAILED.into());
    }
    let mut buffer = vec![0usize; (size as usize).div_ceil(mem::size_of::<usize>())];
    let query_status = unsafe {
        NtQueryInformationProcess(
            handle,
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    };
    if query_status < 0 {
        if let Some(app) = verbose_app {
            log::warn!(
                "[DesktopRestart] windows probe_failed app={app} api=NtQueryInformationProcess ntstatus=0x{:08x} size={size}",
                query_status as u32
            );
        }
        return Err(FAILED.into());
    }
    let value = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    let start = value.Buffer as usize;
    if value.Length % 2 != 0
        || value.Length > value.MaximumLength
        || size as usize > buffer.len() * mem::size_of::<usize>()
        || start % mem::align_of::<u16>() != 0
        || start < buffer.as_ptr() as usize
        || start
            .checked_add(value.Length as usize)
            .is_none_or(|end| end > buffer.as_ptr() as usize + size as usize)
    {
        if let Some(app) = verbose_app {
            log::warn!(
                "[DesktopRestart] windows probe_failed app={app} api=NtQueryInformationProcess_bounds len={} max_len={} size={size}",
                value.Length,
                value.MaximumLength
            );
        }
        return Err(FAILED.into());
    }
    let mut command =
        unsafe { std::slice::from_raw_parts(value.Buffer, usize::from(value.Length) / 2) }.to_vec();
    command.push(0);
    let mut count = 0;
    let argv =
        unsafe { windows_sys::Win32::UI::Shell::CommandLineToArgvW(command.as_ptr(), &mut count) };
    if argv.is_null() {
        log_probe_error(verbose_app, "CommandLineToArgvW", unsafe { GetLastError() });
        return Err(FAILED.into());
    }
    let result = (|| {
        if !(1..=4096).contains(&count) {
            if let Some(app) = verbose_app {
                log::warn!(
                    "[DesktopRestart] windows probe_failed app={app} api=CommandLineToArgvW_count count={count}"
                );
            }
            return Err(FAILED.into());
        }
        let mut args = Vec::new();
        for index in 0..count as usize {
            let value = unsafe { *argv.add(index) };
            let mut length = 0;
            while length < 32768 && unsafe { *value.add(length) } != 0 {
                length += 1;
            }
            if length == 32768 {
                if let Some(app) = verbose_app {
                    log::warn!(
                        "[DesktopRestart] windows probe_failed app={app} api=CommandLineToArgvW_arg_len index={index}"
                    );
                }
                return Err(FAILED.into());
            }
            args.push(utf16(unsafe { std::slice::from_raw_parts(value, length) })?);
        }
        Ok(args)
    })();
    unsafe {
        windows_sys::Win32::Foundation::LocalFree(argv.cast());
    }
    result
}
fn snapshot(verbose_app: Option<&str>) -> Result<Vec<(u32, u32, String)>, String> {
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        log_probe_error(verbose_app, "CreateToolhelp32Snapshot", unsafe {
            GetLastError()
        });
        return Err(FAILED.into());
    }
    let snapshot = Handle(raw);
    let mut entry = PROCESSENTRY32W {
        dwSize: mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    let mut entries = Vec::new();
    while more != 0 {
        entries.push((
            entry.th32ProcessID,
            entry.th32ParentProcessID,
            utf16(&entry.szExeFile)?,
        ));
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    let error = unsafe { GetLastError() };
    if error != ERROR_NO_MORE_FILES {
        log_probe_error(verbose_app, "Process32NextW", error);
        return Err(FAILED.into());
    }
    Ok(entries)
}
fn same_identity(expected: &Process, actual: &Process) -> bool {
    expected.pid == actual.pid
        && expected.created == actual.created
        && normalize(&expected.image) == normalize(&actual.image)
        && expected.aumid == actual.aumid
}
fn same_or_exited(
    process: &Process,
    access: u32,
    verbose_app: Option<&str>,
) -> Result<Option<Handle>, String> {
    let Some(handle) = open_live(process.pid, access, verbose_app)? else {
        return Ok(None);
    };
    if process_exited(handle.0) {
        return Ok(None);
    }
    match identity(handle.0, process.pid, process.parent, verbose_app) {
        Ok(actual) if same_identity(process, &actual) => Ok(Some(handle)),
        Ok(_) => Err(CHANGED.into()),
        Err(_) if process_exited(handle.0) => Ok(None),
        Err(error) => Err(error),
    }
}
struct Windows<'a> {
    processes: &'a [Process],
    close: bool,
    shown: bool,
    failed: bool,
    failure_api: Option<&'static str>,
    failure_code: u32,
}
unsafe extern "system" fn window_callback(window: HWND, context: LPARAM) -> i32 {
    // EnumWindows calls this through the C ABI. A Rust panic crossing that
    // boundary aborts the whole application, so keep every fallible Rust
    // operation inside a catch boundary and convert it into a normal failure.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // EnumWindows calls synchronously; this stack context stays live throughout.
        let context = unsafe { &mut *(context as *mut Windows<'_>) };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
        }
        if let Some(process) = context.processes.iter().find(|process| process.pid == pid) {
            let handle = match same_or_exited(process, 0, None) {
                Ok(Some(handle)) => handle,
                Ok(None) => return 1,
                Err(_) => {
                    context.failed = true;
                    context.failure_api = Some("window_identity");
                    return 0;
                }
            };
            if unsafe { IsWindowVisible(window) } != 0 {
                context.shown = true;
            }
            if context.close && unsafe { PostMessageW(window, WM_CLOSE, 0, 0) } == 0 {
                let last_error = unsafe { GetLastError() };
                if !process_exited(handle.0) && last_error != ERROR_INVALID_WINDOW_HANDLE {
                    context.failed = true;
                    context.failure_api = Some("PostMessageW");
                    context.failure_code = last_error;
                    return 0;
                }
            }
        }
        1
    }));
    match result {
        Ok(continue_enumeration) => continue_enumeration,
        Err(_) => {
            if context != 0 {
                let context = unsafe { &mut *(context as *mut Windows<'_>) };
                context.failed = true;
                context.failure_api = Some("panic");
            }
            0
        }
    }
}
fn windows(processes: &[Process], close: bool, app: &str) -> Result<bool, String> {
    let mut context = Windows {
        processes,
        close,
        shown: false,
        failed: false,
        failure_api: None,
        failure_code: 0,
    };
    let enum_ok = unsafe {
        EnumWindows(
            Some(window_callback),
            &mut context as *mut Windows<'_> as LPARAM,
        )
    };
    if enum_ok == 0 || context.failed {
        let enum_error = if context.failed {
            context.failure_code
        } else {
            unsafe { GetLastError() }
        };
        log::warn!(
            "[DesktopRestart] windows enum_windows_failed app={app} close={close} enum_ok={} api={} code={enum_error}",
            enum_ok != 0,
            context.failure_api.unwrap_or("EnumWindows")
        );
        return Err(RUNNING.into());
    }
    Ok(context.shown)
}
// ShellExecute does not accept a per-process environment. Use the verified
// executable and separate fixed arguments, never a command interpreter.
fn open_executable(app: &str, image: &std::path::Path) -> Result<(), String> {
    let arguments = super::super::launch_arguments(app);
    if !super::super::super::loopback::applies_to_desktop(app) {
        let args = arguments.join(" ");
        return shell(
            app,
            &image.to_string_lossy(),
            (!args.is_empty()).then_some(args.as_str()),
        );
    }
    let mut command = std::process::Command::new(image);
    command
        .args(arguments)
        .env_remove("NODE_OPTIONS")
        .env_remove("ELECTRON_RUN_AS_NODE");
    super::super::super::loopback::for_child(&mut command, app);
    command.spawn().map(|_| ()).map_err(|e| {
        log::warn!(
            "[DesktopRestart] windows launch_failed app={app} kind={:?}",
            e.kind()
        );
        FAILED.into()
    })
}

fn shell(app: &str, file: &str, args: Option<&str>) -> Result<(), String> {
    if file.contains('\0') || args.is_some_and(|args| args.contains('\0')) {
        log::warn!("[DesktopRestart] windows shell_rejected app={app} reason=nul_byte");
        return Err(FAILED.into());
    }
    let file = file.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let args = args.map(|args| args.encode_utf16().chain(Some(0)).collect::<Vec<_>>());
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            file.as_ptr(),
            args.as_ref().map_or(ptr::null(), |args| args.as_ptr()),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        let last_error = unsafe { GetLastError() };
        log::warn!(
            "[DesktopRestart] windows shell_execute_failed app={app} code={} last_error={last_error} has_args={}",
            result as isize,
            args.is_some()
        );
        Err(FAILED.into())
    }
}
#[derive(Default)]
struct ProbeDiagnostics {
    name_hits: usize,
    session_skips: usize,
    owner_skips: usize,
    image_mismatches: usize,
    script_skips: usize,
}

impl Native<'_> {
    fn scan_processes(
        &self,
        mut diag: Option<&mut ProbeDiagnostics>,
        tolerate_errors: bool,
    ) -> Result<Vec<Process>, String> {
        if cfg!(test) || std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
            return Err(FAILED.into());
        }
        let bosagent = if self.app == "bosagent" {
            Some(crate::commands::installed_bosagent_executable().ok_or(FAILED)?)
        } else {
            None
        };
        let verbose_app = if tolerate_errors {
            None
        } else {
            self.verbose_app()
        };
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let programs = std::env::var("ProgramFiles").unwrap_or_default();
        let programs_x86 = std::env::var("ProgramFiles(x86)").unwrap_or_default();
        let mut registered: Option<Vec<String>> = None;
        let mut processes = Vec::new();
        for (pid, parent, name) in snapshot(verbose_app)? {
            if !matches_process_name(self.app, &name) {
                continue;
            }
            if bosagent.as_ref().is_some_and(|path| {
                !path
                    .file_name()
                    .and_then(|file| file.to_str())
                    .is_some_and(|file| file.eq_ignore_ascii_case(&name))
            }) {
                continue;
            }
            if let Some(stats) = diag.as_deref_mut() {
                stats.name_hits += 1;
            }
            let mut caller_session = 0;
            let mut target_session = 0;
            if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut caller_session) } == 0 {
                log_probe_error(verbose_app, "ProcessIdToSessionId_self", unsafe {
                    GetLastError()
                });
                return Err(FAILED.into());
            }
            if unsafe { ProcessIdToSessionId(pid, &mut target_session) } == 0
                || target_session != caller_session
            {
                if let Some(stats) = diag.as_deref_mut() {
                    stats.session_skips += 1;
                }
                continue;
            }
            let handle = match open_live(pid, 0, verbose_app) {
                Ok(Some(handle)) => handle,
                Ok(None) => continue,
                Err(_) if tolerate_errors => {
                    if let Some(stats) = diag.as_deref_mut() {
                        stats.owner_skips += 1;
                    }
                    continue;
                }
                Err(error) => return Err(error),
            };
            if process_exited(handle.0) {
                continue;
            }
            let own_process = match owned(handle.0, pid, verbose_app) {
                Ok(own_process) => own_process,
                Err(_) if process_exited(handle.0) => continue,
                Err(_) if tolerate_errors => {
                    if let Some(stats) = diag.as_deref_mut() {
                        stats.owner_skips += 1;
                    }
                    continue;
                }
                Err(error) => return Err(error),
            };
            if !own_process {
                if let Some(stats) = diag.as_deref_mut() {
                    stats.owner_skips += 1;
                }
                continue;
            }
            let mut process = match identity(handle.0, pid, parent, verbose_app) {
                Ok(process) => process,
                Err(_) if process_exited(handle.0) || tolerate_errors => continue,
                Err(error) => return Err(error),
            };
            let matches = if let Some(path) = &bosagent {
                normalize(&process.image) == normalize(&path.to_string_lossy())
            } else if self.codex_store_only {
                codex_store_image(&process.image, &programs)
                    || codex_store_image(&process.image, &programs_x86)
            } else {
                matches_image_with_registered(
                    self.app,
                    &process.image,
                    &local,
                    &programs,
                    &programs_x86,
                    &[],
                ) || {
                    let entries = registered.get_or_insert_with(|| {
                        crate::commands::registered_windows_desktop_executables(self.app)
                    });
                    matches_registered_image(&process.image, entries)
                        || matches_versioned_workbuddy_registered(self.app, &process.image, entries)
                }
            };
            if !matches {
                if let Some(stats) = diag.as_deref_mut() {
                    stats.image_mismatches += 1;
                }
                continue;
            }
            process.args = match command_line(handle.0, verbose_app) {
                Ok(args) => args,
                Err(_) if process_exited(handle.0) || tolerate_errors => continue,
                Err(error) => return Err(error),
            };
            if !runs_script(&process.args) {
                processes.push(process);
            } else if let Some(stats) = diag.as_deref_mut() {
                stats.script_skips += 1;
            }
        }
        processes.sort_by_key(|process| process.pid);
        Ok(processes)
    }

    fn timeout_diagnostics(&self) -> ProbeDiagnostics {
        let mut diag = ProbeDiagnostics::default();
        let _ = self.scan_processes(Some(&mut diag), true);
        diag
    }
}

impl Runtime for Native<'_> {
    fn app(&self) -> &str {
        self.app
    }
    fn processes(&self) -> Result<Vec<Process>, String> {
        self.scan_processes(None, false)
    }
    fn open_installed(&self, valid: impl Fn() -> bool) -> Result<(), String> {
        enum Target {
            Package(&'static str),
            Executable(std::path::PathBuf),
        }
        let target =
            match cold_launch_aumid(self.app, |family| package_registered(self.app, family))? {
                Some(id) => Target::Package(id),
                None => Target::Executable(installed_image(self.app)?),
            };
        log::info!(
            "[DesktopRestart] windows open_installed app={} target={}",
            self.app,
            match &target {
                Target::Package(_) => "store_package",
                Target::Executable(_) => "exe",
            }
        );
        if !valid() {
            log::warn!(
                "[DesktopRestart] windows open_installed_rejected app={} reason=invalid",
                self.app
            );
            return Err(super::super::super::CONFLICT.into());
        }
        let live = self.processes()?;
        if !live.is_empty() {
            log::warn!(
                "[DesktopRestart] windows open_installed_rejected app={} reason=already_running count={}",
                self.app,
                live.len()
            );
            return Err(CHANGED.into());
        }
        let image = match target {
            Target::Package(id) => {
                launch_package(self.app, id)?;
                log::info!(
                    "[DesktopRestart] windows launch_package_ok app={} phase=open_installed",
                    self.app
                );
                return self.wait_back();
            }
            Target::Executable(image) => image,
        };
        if super::super::super::model_control::uses_native_attach(self.app)
            || !super::super::super::model_control::launch(self.app, &image).inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows open_installed_failed app={} phase=model_control error={error}",
                    self.app
                );
            })?
        {
            open_executable(self.app,&image)?;
            log::info!(
                "[DesktopRestart] windows executable_launch_ok app={} phase=open_installed",
                self.app
            );
        }
        self.wait_back()
    }
    fn close(&self, processes: &[Process]) -> Result<(), String> {
        let mut live = Vec::new();
        let mut handles = Vec::new();
        let verbose_app = self.verbose_app();
        for process in processes {
            if let Some(handle) = same_or_exited(process, 0, verbose_app)? {
                live.push(process.clone());
                handles.push(handle);
            }
        }
        if live.is_empty() {
            return Ok(());
        }
        let result = windows(&live, true, self.app).map(|_| ());
        drop(handles);
        result
    }
    fn wait_closed(&self, processes: &[Process]) -> Result<Closed, String> {
        let main = main_process(processes)?;
        let start = Instant::now();
        loop {
            let live = self.processes()?;
            if live.is_empty() {
                return Ok(Closed::Exited);
            }
            if has_unexpected_live_process(&live, processes, main) {
                log::warn!(
                    "[DesktopRestart] windows wait_closed_unexpected app={} live={} initial={}",
                    self.app,
                    live.len(),
                    processes.len()
                );
                return Err(CHANGED.into());
            }
            if start.elapsed() >= Duration::from_secs(10)
                || (start.elapsed() >= Duration::from_secs(1) && !windows(&live, false, self.app)?)
            {
                return Ok(Closed::Remains);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn end_tree(&self, main: &Process) -> Result<(), String> {
        let verbose_app = self.verbose_app();
        let Some(root) = same_or_exited(main, PROCESS_TERMINATE, verbose_app)? else {
            return Ok(());
        };
        let entries = snapshot(verbose_app)?;
        let mut tree = vec![(main.clone(), root)];
        loop {
            let mut added = false;
            for (pid, parent, _) in &entries {
                if tree.iter().any(|(process, _)| process.pid == *pid) {
                    continue;
                }
                let Some((ancestor, _)) = tree.iter().find(|(process, _)| process.pid == *parent)
                else {
                    continue;
                };
                let Ok(Some(child)) = open_live(*pid, PROCESS_TERMINATE, None) else {
                    continue;
                };
                let Ok(identity) = identity(child.0, *pid, *parent, None) else {
                    continue;
                };
                if identity.created < ancestor.created {
                    continue;
                }
                tree.push((identity, child));
                added = true;
            }
            if !added {
                break;
            }
        }
        // Retained handles prevent PID reuse from redirecting termination. End
        // the verified root first so it cannot intentionally start more workers.
        complete_tree(&tree, |(process, handle)| {
            if process_exited(handle.0) {
                return Ok(());
            }
            match identity(handle.0, process.pid, process.parent, verbose_app) {
                Ok(actual) if same_identity(process, &actual) => {}
                Ok(_) => {
                    log::warn!(
                        "[DesktopRestart] windows end_tree_identity_changed app={}",
                        self.app
                    );
                    return Err(CHANGED.into());
                }
                Err(_) if process_exited(handle.0) => return Ok(()),
                Err(error) => return Err(error),
            }
            if unsafe { TerminateProcess(handle.0, 0) } == 0 {
                let error = unsafe { GetLastError() };
                if !process_exited(handle.0) {
                    log::warn!(
                        "[DesktopRestart] windows terminate_process_failed app={} code={error}",
                        self.app
                    );
                    return Err(RUNNING.into());
                }
            }
            Ok(())
        })
    }
    fn wait_gone(&self) -> Result<(), String> {
        let start = Instant::now();
        loop {
            let live = self.processes().inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows wait_gone_probe_failed app={} elapsed_ms={} error={error}",
                    self.app,
                    start.elapsed().as_millis()
                );
            })?;
            if live.is_empty() {
                return Ok(());
            }
            if start.elapsed() >= Duration::from_secs(10) {
                log::warn!(
                    "[DesktopRestart] windows wait_gone timed out for app={} remaining={}",
                    self.app,
                    live.len()
                );
                return Err(RUNNING.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn launch(&self, main: &Process) -> Result<(), String> {
        let programs = std::env::var("ProgramFiles").unwrap_or_default();
        let programs_x86 = std::env::var("ProgramFiles(x86)").unwrap_or_default();
        if let Some(id) = launch_aumid(self.app, main, &programs)
            .or_else(|| launch_aumid(self.app, main, &programs_x86))
        {
            launch_package(self.app, id)?;
            log::info!(
                "[DesktopRestart] windows launch_package_ok app={} phase=launch",
                self.app
            );
            return Ok(());
        }
        let mut image = std::path::PathBuf::from(&main.image);
        if let Some(parent) = image.parent().filter(|parent| {
            parent.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("app-")
            })
        }) {
            if let (Some(root), Some(name)) = (parent.parent(), image.file_name()) {
                let stub = root.join(name);
                if stub.is_file() {
                    image = stub;
                }
            }
        }
        if !image.is_file() || image.is_symlink() {
            log::warn!(
                "[DesktopRestart] windows launch_rejected app={} is_file={} is_symlink={}",
                self.app,
                image.is_file(),
                image.is_symlink()
            );
            return Err(FAILED.into());
        }
        if !super::super::super::model_control::uses_native_attach(self.app)
            && super::super::super::model_control::launch(self.app, &image).inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows launch_failed app={} phase=model_control error={error}",
                    self.app
                );
            })?
        {
            return Ok(());
        }
        open_executable(self.app, &image)?;
        log::info!(
            "[DesktopRestart] windows executable_launch_ok app={} phase=launch",
            self.app
        );
        Ok(())
    }
    fn wait_back(&self) -> Result<(), String> {
        let start = Instant::now();
        let needs_attach = super::super::super::model_control::uses_native_attach(self.app)
            && super::super::super::model_control::pending(self.app);
        let mut first_seen: Option<Instant> = None;
        loop {
            let live = self.processes().inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows wait_back_probe_failed app={} elapsed_ms={} error={error}",
                    self.app,
                    start.elapsed().as_millis()
                );
            })?;
            if !live.is_empty() {
                let seen_at = *first_seen.get_or_insert_with(Instant::now);
                if needs_attach {
                    if let Some((pid, image)) = ready_attach_target(self.app, &live, |image| {
                        std::path::Path::new(image)
                            .with_file_name("resources")
                            .join("app.asar")
                            .is_file()
                    }) {
                        log::info!(
                            "[DesktopRestart] windows wait_back_ok app={} elapsed_ms={} matched={}",
                            self.app,
                            start.elapsed().as_millis(),
                            live.len()
                        );
                        if let Err(error) = super::super::super::model_control::attach(
                            self.app,
                            std::path::Path::new(image),
                            pid,
                        ) {
                            log::warn!(
                                "[DesktopRestart] windows model_control_attach_failed app={} error={error}",
                                self.app
                            );
                        }
                        return Ok(());
                    }
                    if (matches!(self.app, "workbuddy" | "workbuddy-ai")
                        || seen_at.elapsed() < Duration::from_secs(2))
                        && start.elapsed() < Duration::from_secs(30)
                    {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    log::info!(
                        "[DesktopRestart] windows wait_back_ok app={} elapsed_ms={} matched={}",
                        self.app,
                        start.elapsed().as_millis(),
                        live.len()
                    );
                    log::warn!(
                        "[DesktopRestart] windows model_control_attach_skipped app={} reason=ambiguous_main_process matched={}",
                        self.app,
                        live.len()
                    );
                    return Ok(());
                }
                log::info!(
                    "[DesktopRestart] windows wait_back_ok app={} elapsed_ms={} matched={}",
                    self.app,
                    start.elapsed().as_millis(),
                    live.len()
                );
                return Ok(());
            }
            if start.elapsed() >= Duration::from_secs(30) {
                let diag = self.timeout_diagnostics();
                log::warn!(
                    "[DesktopRestart] Windows wait_back timed out for app={} name_hits={} session_skips={} owner_skips={} image_mismatches={} script_skips={}",
                    self.app,
                    diag.name_hits,
                    diag.session_skips,
                    diag.owner_skips,
                    diag.image_mismatches,
                    diag.script_skips
                );
                return Err(FAILED.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn package_registered(app: &str, family: &str) -> Result<bool, String> {
    // A count-only query does not require opening the protected WindowsApps directory.
    let family = family.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut count = 0;
    let mut buffer_len = 0;
    let result = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            ptr::null_mut(),
            &mut buffer_len,
            ptr::null_mut(),
        )
    };
    match result {
        0 | ERROR_INSUFFICIENT_BUFFER => Ok(count > 0),
        _ => {
            log::warn!(
                "[DesktopRestart] windows package_registered_failed app={app} code={result}"
            );
            Err(FAILED.into())
        }
    }
}

fn launch_package(app: &str, id: &str) -> Result<(), String> {
    let Some(explorer) = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .map(|root| root.join("explorer.exe"))
        .filter(|path| path.is_file())
    else {
        log::warn!(
            "[DesktopRestart] windows launch_package_failed app={app} reason=missing_explorer"
        );
        return Err(FAILED.into());
    };
    shell(
        app,
        &explorer.to_string_lossy(),
        Some(&format!(r"shell:AppsFolder\{id}")),
    )
}

fn installed_image(app: &str) -> Result<std::path::PathBuf, String> {
    if cfg!(test) || std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
        return Err(FAILED.into());
    }
    if app == "bosagent" {
        return crate::commands::installed_bosagent_executable().ok_or_else(|| FAILED.into());
    }
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let programs = std::env::var("ProgramFiles").unwrap_or_default();
    let programs_x86 = std::env::var("ProgramFiles(x86)").unwrap_or_default();
    let registered = crate::commands::registered_windows_desktop_executables(app);
    let mut extra_candidates = Vec::new();
    if app == "claude-desktop" && !local.is_empty() {
        let root = std::path::Path::new(&local).join("AnthropicClaude");
        if root.is_absolute() {
            if let Ok(entries) = std::fs::read_dir(root) {
                let mut versioned = Vec::new();
                for entry in entries.flatten() {
                    for relative in ["claude.exe", r"app\claude.exe"] {
                        let path = entry.path().join(relative);
                        let raw = path.to_string_lossy().into_owned();
                        if matches_image_with_registered(
                            app,
                            &raw,
                            &local,
                            &programs,
                            &programs_x86,
                            &[],
                        ) {
                            versioned.push(raw);
                        }
                    }
                }
                versioned.sort();
                extra_candidates.extend(versioned.into_iter().rev());
            }
        }
    }
    let selected = select_installed_image(
        app,
        &local,
        &programs,
        &programs_x86,
        &registered,
        &extra_candidates,
        |path| {
            let candidate = std::path::Path::new(path);
            candidate.is_absolute() && candidate.is_file() && !candidate.is_symlink()
        },
    )
    .map(std::path::PathBuf::from);
    if selected.is_none() {
        log::warn!(
            "[DesktopRestart] no verified Windows executable found for app={app} registered_count={} local_set={} programs_set={} programs_x86_set={}",
            registered.len(),
            !local.is_empty(),
            !programs.is_empty(),
            !programs_x86.is_empty()
        );
    }
    selected.ok_or_else(|| FAILED.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn enum_windows_callback_contains_a_panic_boundary() {
        let source = include_str!("native.rs");
        let start = source
            .find("unsafe extern \"system\" fn window_callback")
            .unwrap();
        let end = start + source[start..].find("\nfn windows(").unwrap();
        let callback = &source[start..end];
        assert!(
            callback.contains("catch_unwind"),
            "A Rust panic must not unwind through the Win32 callback ABI"
        );
        assert!(
            callback.contains("AssertUnwindSafe"),
            "The callback context requires an explicit unwind-safety assertion"
        );
    }
}
